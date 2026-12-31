"""Exercise the dependency gate with real, offline Cargo resolution."""

from pathlib import Path
import subprocess
import tempfile
import unittest

from check_engine_dependencies import dependency_errors


class EngineDependencies(unittest.TestCase):
    def check(self, sim="", presentation="", common="", domain="", terrain=""):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n'
                'exclude = ["crates/rodio", "crates/wgpu"]\n'
            )
            packages = {
                "generals_game_domain": domain,
                "generals_presentation": presentation,
                "generals-sim": sim,
                "game_engine": common,
                "generals_map": terrain,
                "game-client-rust": "",
                "rodio": "",
                "wgpu": "",
            }
            for name, deps in packages.items():
                folder = root / "crates" / name
                (folder / "src").mkdir(parents=True)
                (folder / "src/lib.rs").touch()
                (folder / "Cargo.toml").write_text(
                    f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n{deps}'
                )
            subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
            return dependency_errors(root)

    def test_dev_edges_and_unselected_common_features_are_excluded(self):
        self.assertEqual([], self.check(
            sim='[dependencies]\ngame_engine.path = "../game_engine"\n'
                '[dev-dependencies]\ngame-client-rust.path = "../game-client-rust"',
            common='[dependencies]\nrodio.path = "../rodio"\n'
                   'wgpu = { path = "../wgpu", optional = true }',
            presentation='[dependencies]\ngenerals_game_domain.path = "../generals_game_domain"',
        ))

    def test_renamed_target_specific_optional_dependency_is_rejected(self):
        errors = self.check(
            presentation='[target.\'cfg(windows)\'.dependencies]\n'
                         'client = { package = "game-client-rust", path = "../game-client-rust", optional = true }'
        )
        self.assertEqual(1, len(errors))
        self.assertIn("generals_presentation depends on game-client-rust", errors[0])

    def test_domain_may_not_import_the_simulation(self):
        errors = self.check(domain='[dependencies]\ngenerals-sim.path = "../generals-sim"')
        self.assertEqual(1, len(errors))
        self.assertIn("generals_game_domain depends on generals-sim", errors[0])

    def test_transitive_graphics_and_second_audio_route_are_rejected(self):
        errors = self.check(
            sim='[dependencies]\ngame_engine.path = "../game_engine"\ngenerals_map.path = "../generals_map"',
            common='[dependencies]\nrodio.path = "../rodio"\nwgpu.path = "../wgpu"',
            terrain='[dependencies]\nrodio.path = "../rodio"',
        )
        self.assertEqual(2, len(errors))
        self.assertIn("generals-sim depends on rodio", errors[0])
        self.assertIn("generals-sim depends on wgpu", errors[1])

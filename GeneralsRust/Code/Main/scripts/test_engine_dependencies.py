"""Exercise the dependency gate with real, offline Cargo resolution."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from check_engine_dependencies import dependency_errors


class EngineDependencies(unittest.TestCase):
    def check(self, sim="", presentation="", common="", domain="", transport="", main="", bridge="", assets="", core="", logic=""):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n'
                'exclude = ["crates/rodio", "crates/cpal", "crates/wgpu"]\n'
            )
            packages = {
                "generals_game_domain": domain,
                "generals_presentation": presentation,
                "generals-sim": sim,
                "generals_main": main,
                "generals-three-bridge": bridge,
                "generals-three-transport": transport,
                "game_engine": common,
                "gamelogic": logic,
                "ww3d-assets": assets,
                "ww3d-core": core,
                "ww3d-renderer-3d": "",
                "game-client-rust": "",
                "rodio": "",
                "cpal": "",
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
            sim='[dependencies]\ngame_engine = { path = "../game_engine", default-features = false }\n'
                '[dev-dependencies]\ngame-client-rust.path = "../game-client-rust"',
            common='[features]\ndefault = ["dep:rodio"]\n'
                   '[dependencies]\nrodio = { path = "../rodio", optional = true }\n'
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

    def test_transitive_graphics_and_audio_through_common_are_rejected(self):
        errors = self.check(
            sim='[dependencies]\ngame_engine.path = "../game_engine"',
            common='[dependencies]\nrodio.path = "../rodio"\nwgpu.path = "../wgpu"',
        )
        self.assertEqual(2, len(errors))
        self.assertIn("generals-sim depends on rodio", errors[0])
        self.assertIn("generals-sim depends on wgpu", errors[1])

    def test_transport_takes_presentation_values_but_cannot_open_a_match(self):
        presentation = '[dependencies]\ngenerals_presentation.path = "../generals_presentation"'
        self.assertEqual([], self.check(transport=presentation))
        errors = self.check(transport=presentation + '\ngenerals_main.path = "../generals_main"')
        self.assertTrue(any("generals-three-transport depends on generals_main" in e for e in errors))

    def test_native_client_never_needs_the_experimental_web_transport(self):
        errors = self.check(main='[dependencies]\ngenerals-three-transport.path = "../generals-three-transport"')
        self.assertEqual(["generals_main depends on generals-three-transport"], errors)

    def test_only_bridge_fixtures_can_mutate_the_world_directly(self):
        main = "[features]\nscenario-authoring = []"
        grant = 'generals_main = { path = "../generals_main", features = ["scenario-authoring"] }'
        self.assertEqual([], self.check(main=main, bridge="[dev-dependencies]\n" + grant))
        self.assertEqual(
            ["generals-three-bridge enables scenario-authoring outside tests"],
            self.check(main=main, bridge="[dependencies]\n" + grant),
        )

    def test_match_host_accepts_optional_client_but_rejects_it_through_common(self):
        main = ('[features]\ndefault = ["dep:client"]\n[dependencies]\n'
                'client = { package = "game-client-rust", path = "../game-client-rust", optional = true }\n'
                'game_engine.path = "../game_engine"\n'
                '[dev-dependencies]\nclient = { package = "game-client-rust", path = "../game-client-rust" }')
        self.assertEqual([], self.check(main=main))
        self.assertEqual(
            ["generals_main --no-default-features depends on game-client-rust"],
            self.check(main=main, common='[dependencies]\ngame-client-rust.path = "../game-client-rust"'),
        )

    def test_bridge_only_loads_native_ui_for_comparison_tests(self):
        main = ('[features]\ndefault = ["dep:client"]\n[dependencies]\n'
                'client = { package = "game-client-rust", path = "../game-client-rust", optional = true }')
        bridge = ('[dependencies]\ngenerals_main = { path = "../generals_main", default-features = false }\n'
                  '[dev-dependencies]\ngame-client-rust.path = "../game-client-rust"')
        self.assertEqual([], self.check(main=main, bridge=bridge))
        self.assertEqual(
            ["generals-three-bridge depends on game-client-rust outside tests"],
            self.check(main=main, bridge=bridge.replace(", default-features = false", "")),
        )

    def test_cpu_assets_reject_gpu_dependencies_through_core(self):
        assets = '[dependencies]\nww3d-core.path = "../ww3d-core"'
        self.assertEqual([], self.check(assets=assets))
        errors = self.check(assets=assets, core='[dependencies]\nwgpu.path = "../wgpu"')
        self.assertEqual(1, len(errors))
        self.assertIn("ww3d-assets depends on wgpu", errors[0])

    def test_renderer_is_allowed_only_in_client_and_dev_graphs(self):
        main = ('[features]\ndefault = ["renderer"]\nrenderer = ["dep:ww3d-renderer-3d"]\n'
                '[dependencies]\nww3d-renderer-3d = { path = "../ww3d-renderer-3d", optional = true }')
        bridge = ('[dependencies]\ngenerals_main = { path = "../generals_main", default-features = false }\n'
                  '[dev-dependencies]\nww3d-renderer-3d.path = "../ww3d-renderer-3d"')
        self.assertEqual([], self.check(main=main, bridge=bridge))
        self.assertEqual(
            ["generals-three-bridge depends on ww3d-renderer-3d outside tests"],
            self.check(main=main, bridge=bridge.replace(
                "default-features = false", 'features = ["renderer"], default-features = false'
            )),
        )
        self.assertEqual(
            ["generals-three-bridge directly depends on ww3d-renderer-3d"],
            self.check(bridge='[dependencies]\nrenderer = { package = "ww3d-renderer-3d", path = "../ww3d-renderer-3d" }'),
        )

    def test_headless_hosts_reject_transitive_renamed_gpu_on_any_target(self):
        errors = self.check(
            common="""[target.'cfg(windows)'.dependencies]
device = { package = "wgpu", path = "../wgpu" }""",
            main='[dependencies]\ngame_engine.path = "../game_engine"',
            bridge='[dependencies]\ngenerals_main = { path = "../generals_main", default-features = false }',
        )
        self.assertCountEqual([
            "generals_main --no-default-features depends on wgpu",
            "generals-three-bridge depends on wgpu outside tests",
        ], errors)

    def test_headless_roots_reject_transitive_and_target_specific_audio(self):
        errors = self.check(
            logic='[features]\ndefault = ["dep:game_engine"]\n'
                  '[dependencies]\ngame_engine = { path = "../game_engine", optional = true }',
            common='[dependencies]\nrodio.path = "../rodio"',
            main='[target.\'cfg(windows)\'.dependencies]\n'
                 'output = { package = "cpal", path = "../cpal" }',
            bridge='[target.\'cfg(target_os = "macos")\'.dependencies]\ngame_engine.path = "../game_engine"',
        )
        self.assertCountEqual([
            "gamelogic depends on rodio on native targets",
            "generals_main --no-default-features depends on cpal on native targets",
            "generals-three-bridge depends on rodio on native targets",
        ], errors)

    def test_client_browser_and_fixture_audio_are_allowed(self):
        self.assertEqual([], self.check(
            main='[features]\ndefault = ["dep:rodio"]\n'
                 '[dependencies]\nrodio = { path = "../rodio", optional = true }\n'
                 '[target.\'cfg(target_arch = "wasm32")\'.dependencies]\ngame_engine.path = "../game_engine"',
            common='[dependencies]\nrodio.path = "../rodio"',
            logic='[dev-dependencies]\nrodio.path = "../rodio"',
            bridge='[dependencies]\ngenerals_main = { path = "../generals_main", default-features = false }\n'
                   '[dev-dependencies]\ngenerals_main.path = "../generals_main"',
        ))


@unittest.skipIf(os.name == "nt", "Windows build hosts require Cargo's icon compiler")
class NativeLinkDirectives(unittest.TestCase):
    """Cargo tree cannot see libraries requested directly by build.rs."""

    def test_platform_links_follow_host_features(self):
        script = Path(__file__).resolve().parents[1] / "build.rs"
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "build-script"
            for renderer, client in ((False, False), (True, False), (True, True)):
                flags = []
                if renderer:
                    flags.extend(["--cfg", 'feature="renderer"'])
                if client:
                    flags.extend(["--cfg", 'feature="game_client"'])
                subprocess.run(["rustc", "--edition=2024", script, "-o", binary, *flags], check=True)
                for target, graphics, audio in (
                    ("macos", ("framework=Metal", "framework=QuartzCore"),
                     ("framework=AudioToolbox", "framework=CoreAudio")),
                    ("linux", ("X11", "Xi", "Xrandr"), ("asound",)),
                    ("windows", (), ()),
                ):
                    with self.subTest(target=target, renderer=renderer, client=client):
                        env = dict(os.environ, CARGO_CFG_TARGET_OS=target, CARGO_CFG_TARGET_ARCH="x86_64")
                        lines = subprocess.check_output([binary], env=env, text=True).splitlines()
                        for library in graphics:
                            self.assertEqual(f"cargo:rustc-link-lib={library}" in lines, renderer)
                        for library in audio:
                            self.assertEqual(f"cargo:rustc-link-lib={library}" in lines, client)
                        if target == "windows":
                            self.assertNotIn("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS", lines)
                            self.assertEqual(
                                "cargo:rustc-link-arg-bin=generals=/SUBSYSTEM:WINDOWS" in lines,
                                renderer,
                            )

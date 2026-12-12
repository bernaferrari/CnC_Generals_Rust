#!/usr/bin/env python3
"""Exercise the actual GPUI child with macOS keyboard events.

Run from GeneralsRust with the path to a gpui-menu build. Only the spawned
process receives input. This exercises menu dispatch, not engine gameplay.
"""
import argparse
import ctypes as c
import json
from pathlib import Path
import queue
import subprocess
import threading
import time

# Carbon virtual key codes, independent of the current input language.
DOWN, UP, ENTER, SPACE, ESC, TAB, RIGHT = 125, 126, 36, 49, 53, 48, 124


def send_keys(pid, *codes):
    cg = c.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
    cf = c.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    cg.CGEventCreateKeyboardEvent.argtypes = [c.c_void_p, c.c_uint16, c.c_bool]
    cg.CGEventCreateKeyboardEvent.restype = c.c_void_p
    cg.CGEventSetFlags.argtypes = [c.c_void_p, c.c_uint64]
    cg.CGEventSetFlags.restype = None
    cg.CGEventPostToPid.argtypes = [c.c_int, c.c_void_p]
    cg.CGEventPostToPid.restype = None
    cf.CFRelease.argtypes = [c.c_void_p]
    cf.CFRelease.restype = None
    for code in codes:
        for pressed in (True, False):
            event = cg.CGEventCreateKeyboardEvent(None, code, pressed)
            if not event:
                raise RuntimeError("could not create key event")
            try:
                cg.CGEventSetFlags(event, 0)
                cg.CGEventPostToPid(pid, event)
            finally:
                cf.CFRelease(event)
            time.sleep(0.08)


def button(name, enabled=True, checked=None):
    return {"Action": {"action": {"Press": name}, "alternate": None,
                       "text": name.split(":")[-1], "enabled": enabled,
                       "selected": checked, "checkbox": checked is not None}}


def exercise(child):
    messages = queue.Queue()

    def read():
        for line in child.stdout:
            messages.put(json.loads(line))
        messages.put(None)

    threading.Thread(target=read, daemon=True).start()

    def expect(expected):
        try:
            actual = messages.get(timeout=30)
        except queue.Empty:
            raise RuntimeError(f"timed out waiting for {expected}, check macOS input permissions") from None
        if actual != expected:
            raise AssertionError(f"expected {expected}, received {actual}")

    def present(revision, layout, controls):
        screen = {"layout": layout, "controls": controls, "shell_backdrop": None}
        print(json.dumps({"revision": revision, "screen": screen}), file=child.stdin, flush=True)
        expect({"Presented": revision})

    def activate(revision, action, *keys):
        send_keys(child.pid, *keys)
        expect({"Activate": {"revision": revision, "action": action, "edits": []}})

    first = "MainMenu.wnd:ButtonSinglePlayer"
    last = "MainMenu.wnd:ButtonOptions"
    present(1, "mainmenu.wnd", [button(first), button("Unavailable", False), button(last)])
    activate(1, {"Press": first}, DOWN, ENTER)
    activate(1, {"Press": last}, DOWN, SPACE)
    activate(1, {"Press": first}, UP, ENTER)
    back = "SinglePlayerMenu.wnd:ButtonBack"
    present(2, "singleplayermenu.wnd", [button(back)])
    send_keys(child.pid, ESC)
    expect({"Escape": 2})
    present(3, "optionsmenu.wnd", [button("Shadows", checked=False)])
    activate(3, {"Press": "Shadows"}, TAB, SPACE)
    present(4, "audio.wnd", [{"Slider": {"name": "Music", "text": "Music",
                                         "min": 0, "max": 10, "enabled": True, "value": 4}}])
    activate(4, {"SetSlider": {"name": "Music", "value": 5}}, TAB, RIGHT)
    choices = {"name": "Army", "current_text": "Random", "selected": 0, "enabled": True,
               "items": [{"text": text, "enabled": enabled} for text, enabled in
                         [("Random", True), ("Unavailable", False), ("USA", True)]]}
    present(5, "lobby.wnd", [{"Choices": choices}])
    send_keys(child.pid, TAB, ENTER)
    time.sleep(0.4)
    activate(5, {"Select": {"name": "Army", "index": 2}}, DOWN, ENTER)
    # A final presented event also catches duplicate key-up activations.
    present(6, "mainmenu.wnd", [button(first)])
    for revision, name in enumerate(("SingleBack", "LoadReplayBack", "DiffBack", "MultiBack"), 7):
        present(revision, "mainmenu.wnd", [button("MainMenu.wnd:Button" + name)])
        send_keys(child.pid, ESC)
        expect({"Escape": revision})

    maps = "SkirmishMapSelectMenu.wnd:ListboxMap"
    def tile(index, enabled):
        return {"MapTile": {"action": {"Select": {"name": maps, "index": index}},
                            "text": f"Map {index} (4)", "enabled": enabled,
                            "selected": False, "image": None}}

    present(11, "skirmishmapselectmenu.wnd", [tile(0, False), tile(1, True)])
    activate(11, {"Select": {"name": maps, "index": 1}}, TAB, ENTER)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with subprocess.Popen([args.binary.resolve(), "--generals-gpui-menu-process"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
        try:
            exercise(child)
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
    if child.returncode != 0:
        raise SystemExit(f"GPUI child exited with {child.returncode}")
    print("GPUI navigation, disabled controls, Escape, checkbox, slider and picker passed")

use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::core::subsystems::InGameUISubsystem;
use game_client_rust::gui::callbacks::{
    drive_os_wnd_quit_menu_save_load_like_cpp, ensure_live_popup_save_load_layout,
    ensure_live_quit_menu_layout, toggle_quit_menu_receiving,
};
use std::process::Command;

fn window(
    kind: &str,
    name: &str,
    rect: (i32, i32, i32, i32),
    system: &str,
    hidden: bool,
) -> String {
    let (x, y, r, b) = rect;
    format!(
        "WINDOW\n WINDOWTYPE = {kind};\n SCREENRECT = UPPERLEFT: {x} {y}, BOTTOMRIGHT: {r} {b}, CREATIONRESOLUTION: 800 600;\n NAME = \"{name}\";\n STATUS = ENABLED{};\n STYLE = {kind};\n SYSTEMCALLBACK = \"{system}\";\n INPUTCALLBACK = \"[None]\";\n",
        if hidden { "+HIDDEN" } else { "" }
    )
}
fn fixtures(base: &std::path::Path) {
    let menus = base.join("Window/Menus");
    std::fs::create_dir_all(&menus).unwrap();
    let head = "FILE_VERSION = 2;\nSTARTLAYOUTBLOCK\n LAYOUTINIT = [None];\n LAYOUTUPDATE = [None];\n LAYOUTSHUTDOWN = [None];\nENDLAYOUTBLOCK\n";
    let mut quit = head.to_string();
    quit.push_str(&window(
        "USER",
        "QuitMenu.wnd:QuitMenuParent",
        (200, 100, 600, 500),
        "QuitMenuSystem",
        false,
    ));
    quit.push_str("CHILD\n");
    quit.push_str(&window(
        "PUSHBUTTON",
        "QuitMenu.wnd:ButtonSaveLoad",
        (240, 130, 440, 170),
        "[None]",
        false,
    ));
    quit.push_str("END\nENDALLCHILDREN\nEND\n");
    std::fs::write(menus.join("QuitMenu.wnd"), quit).unwrap();
    let mut popup = head.replace("LAYOUTINIT = [None]", "LAYOUTINIT = SaveLoadMenuInit");
    popup.push_str(
        &window(
            "USER",
            "PopupSaveLoad.wnd:SaveLoadMenu",
            (100, 50, 700, 550),
            "SaveLoadMenuSystem",
            false,
        )
        .replace("INPUTCALLBACK = \"[None]\"", "INPUTCALLBACK = \"SaveLoadMenuInput\""),
    );
    popup.push_str("CHILD\n");
    popup.push_str(&window(
        "USER", "PopupSaveLoad.wnd:MenuButtonFrame", (110, 70, 210, 240),
        "PassSelectedButtonsToParentSystem", false,
    ));
    popup.push_str("CHILD\n");
    for (name, y) in [
        ("ButtonBack", 80),
        ("ButtonSave", 120),
        ("ButtonLoad", 160),
        ("ButtonDelete", 200),
    ] {
        popup.push_str(&window(
            "PUSHBUTTON", &format!("PopupSaveLoad.wnd:{name}"),
            (120, y, 200, y + 30), "[None]", false,
        ));
        popup.push_str("END\n");
    }
    popup.push_str("ENDALLCHILDREN\nEND\n");
    popup.push_str(&window(
        "SCROLLLISTBOX", "PopupSaveLoad.wnd:ListboxGames",
        (220, 90, 400, 180), "[None]", false,
    ));
    popup.push_str("END\n");
    for (parent, controls) in [
        ("LoadConfirmParent", [("ButtonLoadConfirm", "PUSHBUTTON"), ("ButtonLoadCancel", "PUSHBUTTON"), ("", "")]),
        ("OverwriteConfirmParent", [("ButtonOverwriteConfirm", "PUSHBUTTON"), ("ButtonOverwriteCancel", "PUSHBUTTON"), ("", "")]),
        ("SaveDescParent", [("ButtonSaveDescConfirm", "PUSHBUTTON"), ("ButtonSaveDescCancel", "PUSHBUTTON"), ("EntryDesc", "ENTRYFIELD")]),
        ("DeleteConfirmParent", [("ButtonDeleteConfirm", "PUSHBUTTON"), ("ButtonDeleteCancel", "PUSHBUTTON"), ("", "")]),
    ] {
        popup.push_str(&window(
            "USER", &format!("PopupSaveLoad.wnd:{parent}"), (410, 200, 690, 360),
            "PassSelectedButtonsToParentSystem", true,
        ));
        popup.push_str("CHILD\n");
        for (index, (name, kind)) in controls.into_iter().enumerate() {
            if !name.is_empty() {
                let y = 210 + index as i32 * 40;
                popup.push_str(&window(
                    kind, &format!("PopupSaveLoad.wnd:{name}"), (430, y, 570, y + 30),
                    "[None]", false,
                ));
                popup.push_str("END\n");
            }
        }
        popup.push_str("ENDALLCHILDREN\nEND\n");
    }
    popup.push_str("ENDALLCHILDREN\nEND\n");
    std::fs::write(menus.join("PopupSaveLoad.wnd"), popup).unwrap();
}

fn click(client: &mut GameClient, name: &str) -> bool {
    client.with_window_event_effects(None, |effects| {
        game_client_rust::gui::dispatch_os_click_named_window(
            &format!("PopupSaveLoad.wnd:{name}"),
            effects,
        )
    })
}

fn enabled(client: &GameClient, name: &str) -> bool {
    client.window_manager_owner().with_manager_ref(|manager| {
        manager
            .find_window_by_name(&format!("PopupSaveLoad.wnd:{name}"))
            .unwrap()
            .borrow()
            .is_enabled()
    })
}

fn hidden(client: &GameClient, name: &str) -> bool {
    client.window_manager_owner().with_manager_ref(|manager| {
        manager
            .find_window_by_name(&format!("PopupSaveLoad.wnd:{name}"))
            .unwrap()
            .borrow()
            .is_hidden()
    })
}

fn open_popup(client: &mut GameClient) {
    client.with_window_event_effects(None, |effects| {
        assert!(drive_os_wnd_quit_menu_save_load_like_cpp(effects));
        assert!(effects.with_manager(|manager, effects| {
            ensure_live_popup_save_load_layout(manager, effects)
        }));
    });
}

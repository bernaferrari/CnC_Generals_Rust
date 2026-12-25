use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::gui::callbacks::message_box::*;
use game_client_rust::gui::{WindowMessage, WindowMsgHandled};
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::cell::RefCell;
use std::rc::Rc;

fn provision_message_box_wnd() {
    // The production callback intentionally loads the authored layout. Keep a
    // small authored-equivalent fixture in the C++ loose-install shape
    // (<cwd>/Window/Menus/MessageBox.wnd) instead of mocking creation.
    let root = std::env::temp_dir().join("gameclient_message_box_owner_wnd_fixture");
    let menus = root.join("Window/Menus");
    std::fs::create_dir_all(&menus).unwrap();
    let content = r#"FILE_VERSION = 2;
STARTLAYOUTBLOCK
LAYOUTINIT = [None];
LAYOUTUPDATE = [None];
LAYOUTSHUTDOWN = [None];
ENDLAYOUTBLOCK
WINDOW
WINDOWTYPE = USER;
SCREENRECT = 0 0 240 120;
NAME = "MessageBox.wnd:MessageBoxParent";
STATUS = ENABLED;
SYSTEMCALLBACK = MessageBoxSystem;
INPUTCALLBACK = [None];
CHILD
WINDOW
WINDOWTYPE = STATICTEXT;
SCREENRECT = 10 5 230 25;
NAME = "MessageBox.wnd:StaticTextTitle";
STATUS = ENABLED;
END
CHILD
WINDOW
WINDOWTYPE = STATICTEXT;
SCREENRECT = 10 30 230 65;
NAME = "MessageBox.wnd:StaticTextMessage";
STATUS = ENABLED;
END
CHILD
WINDOW
WINDOWTYPE = PUSHBUTTON;
SCREENRECT = 20 80 80 105;
NAME = "MessageBox.wnd:ButtonOk";
STATUS = ENABLED+HIDDEN;
END
CHILD
WINDOW
WINDOWTYPE = PUSHBUTTON;
SCREENRECT = 20 80 80 105;
NAME = "MessageBox.wnd:ButtonYes";
STATUS = ENABLED+HIDDEN;
END
CHILD
WINDOW
WINDOWTYPE = PUSHBUTTON;
SCREENRECT = 90 80 150 105;
NAME = "MessageBox.wnd:ButtonNo";
STATUS = ENABLED+HIDDEN;
END
CHILD
WINDOW
WINDOWTYPE = PUSHBUTTON;
SCREENRECT = 160 80 220 105;
NAME = "MessageBox.wnd:ButtonCancel";
STATUS = ENABLED+HIDDEN;
END
ENDALLCHILDREN
END
"#;
    let target = menus.join("MessageBox.wnd");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch = menus.join(format!(".MessageBox.{nonce}.tmp"));
    std::fs::write(&scratch, content).unwrap();
    std::fs::rename(&scratch, &target).unwrap();
    std::env::set_current_dir(&root).unwrap();
}

fn client() -> GameClient {
    GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap()
}

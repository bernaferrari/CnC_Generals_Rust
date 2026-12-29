use super::*;

fn parse_u32_token(args: &[&str]) -> INIResult<u32> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_unsigned_int(token)
}

fn parse_i32_token(args: &[&str]) -> INIResult<i32> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_int(token)
}

fn parse_string_token(args: &[&str]) -> INIResult<String> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_ascii_string(token)
}

pub(super) fn cpp_add_image_layer(layer: i32) -> i32 {
    if (0..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32).contains(&layer) {
        layer
    } else {
        0
    }
}

pub(super) fn parse_icoord2d(args: &[&str]) -> INIResult<(i32, i32)> {
    let mut x = 0i32;
    let mut y = 0i32;

    let mut i = 0usize;
    while i < args.len() {
        let token = args[i];
        if let Some(rest) = token.strip_prefix("X:") {
            let value_str = if rest.is_empty() && i + 1 < args.len() {
                i += 1;
                args[i]
            } else {
                rest
            };
            x = INI::parse_int(value_str)?;
        } else if let Some(rest) = token.strip_prefix("Y:") {
            let value_str = if rest.is_empty() && i + 1 < args.len() {
                i += 1;
                args[i]
            } else {
                rest
            };
            y = INI::parse_int(value_str)?;
        }
        i += 1;
    }

    Ok((x, y))
}

fn parse_rgba_tokens(args: &[&str]) -> INIResult<(f32, f32, f32, f32)> {
    if args.len() >= 4 {
        return Ok((
            INI::parse_real(args[0])?,
            INI::parse_real(args[1])?,
            INI::parse_real(args[2])?,
            INI::parse_real(args[3])?,
        ));
    }

    // Allow packed ARGB/RGBA integer values for compatibility.
    if args.len() == 1 {
        let packed = INI::parse_unsigned_int(args[0])?;
        let a = ((packed >> 24) & 0xff) as f32 / 255.0;
        let r = ((packed >> 16) & 0xff) as f32 / 255.0;
        let g = ((packed >> 8) & 0xff) as f32 / 255.0;
        let b = (packed & 0xff) as f32 / 255.0;
        return Ok((r, g, b, a));
    }

    Err(INIError::InvalidData)
}

macro_rules! parse_u32_field {
    ($fn_name:ident, $($field:ident).+) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$($field).+ = parse_u32_token(args)?;
            Ok(())
        }
    };
}

macro_rules! parse_i32_field {
    ($fn_name:ident, $($field:ident).+) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$($field).+ = parse_i32_token(args)?;
            Ok(())
        }
    };
}

macro_rules! parse_string_field {
    ($fn_name:ident, $($field:ident).+) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$($field).+ = parse_string_token(args)?;
            Ok(())
        }
    };
}

parse_u32_field!(parse_screen_width, layout.screen_width);
parse_u32_field!(parse_screen_height, layout.screen_height);
parse_u32_field!(parse_side_panel_width, layout.side_panel_width);
parse_u32_field!(parse_side_panel_height, layout.side_panel_height);
parse_u32_field!(parse_button_panel_width, layout.button_panel_width);
parse_u32_field!(parse_button_panel_height, layout.button_panel_height);
parse_u32_field!(parse_command_bar_width, layout.command_bar_width);
parse_u32_field!(parse_command_bar_height, layout.command_bar_height);
parse_i32_field!(parse_control_bar_x, control_bar.x);
parse_i32_field!(parse_control_bar_y, control_bar.y);
parse_u32_field!(parse_control_bar_width, control_bar.width);
parse_u32_field!(parse_control_bar_height, control_bar.height);
parse_i32_field!(parse_minimap_x, minimap.x);
parse_i32_field!(parse_minimap_y, minimap.y);
parse_u32_field!(parse_minimap_width, minimap.width);
parse_u32_field!(parse_minimap_height, minimap.height);
parse_i32_field!(parse_power_bar_x, power_bar.x);
parse_i32_field!(parse_power_bar_y, power_bar.y);
parse_u32_field!(parse_power_bar_width, power_bar.width);
parse_u32_field!(parse_power_bar_height, power_bar.height);
parse_i32_field!(parse_money_display_x, money_display.x);
parse_i32_field!(parse_money_display_y, money_display.y);
parse_u32_field!(parse_money_display_width, money_display.width);
parse_u32_field!(parse_money_display_height, money_display.height);
parse_i32_field!(parse_general_exp_bar_x, general_exp_bar.x);
parse_i32_field!(parse_general_exp_bar_y, general_exp_bar.y);
parse_u32_field!(parse_general_exp_bar_width, general_exp_bar.width);
parse_u32_field!(parse_general_exp_bar_height, general_exp_bar.height);
parse_i32_field!(parse_chat_panel_x, chat_panel.x);
parse_i32_field!(parse_chat_panel_y, chat_panel.y);
parse_u32_field!(parse_chat_panel_width, chat_panel.width);
parse_u32_field!(parse_chat_panel_height, chat_panel.height);
parse_i32_field!(parse_beacon_panel_x, beacon_panel.x);
parse_i32_field!(parse_beacon_panel_y, beacon_panel.y);
parse_u32_field!(parse_beacon_panel_width, beacon_panel.width);
parse_u32_field!(parse_beacon_panel_height, beacon_panel.height);
parse_i32_field!(parse_popup_message_x, popup_message.x);
parse_i32_field!(parse_popup_message_y, popup_message.y);
parse_u32_field!(parse_popup_message_width, popup_message.width);
parse_u32_field!(parse_popup_message_height, popup_message.height);
parse_string_field!(parse_background_image, skin.background_image);
parse_string_field!(parse_button_layout, skin.button_layout);
parse_string_field!(parse_font_name, skin.font_name);
parse_u32_field!(parse_font_size, skin.font_size);
macro_rules! parse_coord_field {
    ($fn_name:ident, $($field:ident).+) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            let (x, y) = parse_icoord2d(args)?;
            scheme.$($field).+ = ICoord2D { x, y };
            Ok(())
        }
    };
}

fn parse_build_up_clock_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    scheme.skin.build_up_clock_color = INI::parse_color_int_ordered(args)?;
    Ok(())
}

fn parse_command_bar_border_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    scheme.skin.command_bar_border_color = INI::parse_color_int_ordered(args)?;
    Ok(())
}

macro_rules! parse_button_border_color {
    ($fn_name:ident, $($field:ident).+) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$($field).+ = Some(INI::parse_color_int_ordered(args)?);
            Ok(())
        }
    };
}

parse_button_border_color!(parse_button_border_build_color, skin.button_border_build_color);
parse_button_border_color!(parse_button_border_action_color, skin.button_border_action_color);
parse_button_border_color!(
    parse_button_border_upgrade_color,
    skin.button_border_upgrade_color
);
parse_button_border_color!(parse_button_border_system_color, skin.button_border_system_color);

parse_string_field!(parse_queue_button_image, indicators.queue_button_image);
parse_string_field!(parse_right_hud_image, indicators.right_hud_image);
parse_string_field!(parse_options_button_enable, options_button.normal);
parse_string_field!(parse_options_button_hightlited, options_button.highlighted);
parse_string_field!(parse_options_button_pushed, options_button.pushed);
parse_string_field!(parse_options_button_disabled, options_button.disabled);
parse_string_field!(parse_idle_worker_button_enable, idle_worker_button.normal);
parse_string_field!(
    parse_idle_worker_button_hightlited,
    idle_worker_button.highlighted
);
parse_string_field!(parse_idle_worker_button_pushed, idle_worker_button.pushed);
parse_string_field!(
    parse_idle_worker_button_disabled,
    idle_worker_button.disabled
);
parse_string_field!(parse_buddy_button_enable, buddy_button.normal);
parse_string_field!(parse_buddy_button_hightlited, buddy_button.highlighted);
parse_string_field!(parse_buddy_button_pushed, buddy_button.pushed);
parse_string_field!(parse_buddy_button_disabled, buddy_button.disabled);
parse_string_field!(parse_beacon_button_enable, beacon_button.normal);
parse_string_field!(parse_beacon_button_hightlited, beacon_button.highlighted);
parse_string_field!(parse_beacon_button_pushed, beacon_button.pushed);
parse_string_field!(parse_beacon_button_disabled, beacon_button.disabled);
parse_string_field!(parse_general_button_enable, general_button.normal);
parse_string_field!(parse_general_button_hightlited, general_button.highlighted);
parse_string_field!(parse_general_button_pushed, general_button.pushed);
parse_string_field!(parse_general_button_disabled, general_button.disabled);
parse_string_field!(parse_u_attack_button_enable, u_attack_button.normal);
parse_string_field!(parse_u_attack_button_hightlited, u_attack_button.highlighted);
parse_string_field!(parse_u_attack_button_pushed, u_attack_button.pushed);
parse_string_field!(parse_min_max_button_enable, min_max_button.normal);
parse_string_field!(parse_min_max_button_hightlited, min_max_button.highlighted);
parse_string_field!(parse_min_max_button_pushed, min_max_button.pushed);
parse_string_field!(parse_toggle_button_up_in, toggles.toggle_button_up_in);
parse_string_field!(parse_toggle_button_up_on, toggles.toggle_button_up_on);
parse_string_field!(parse_toggle_button_up_pushed, toggles.toggle_button_up_pushed);
parse_string_field!(parse_toggle_button_down_in, toggles.toggle_button_down_in);
parse_string_field!(parse_toggle_button_down_on, toggles.toggle_button_down_on);
parse_string_field!(parse_toggle_button_down_pushed, toggles.toggle_button_down_pushed);
parse_string_field!(parse_gen_bar_button_in, toggles.gen_bar_button_in);
parse_string_field!(parse_gen_bar_button_on, toggles.gen_bar_button_on);
parse_string_field!(parse_exp_bar_foreground_image, indicators.exp_bar_foreground_image);
parse_string_field!(parse_gen_arrow, indicators.gen_arrow);
parse_string_field!(parse_command_marker_image, indicators.command_marker_image);
parse_string_field!(parse_power_purchase_image, indicators.power_purchase_image);
parse_coord_field!(parse_min_max_ul, anchors.min_max_ul);
parse_coord_field!(parse_min_max_lr, anchors.min_max_lr);
parse_coord_field!(parse_general_ul, anchors.general_ul);
parse_coord_field!(parse_general_lr, anchors.general_lr);
parse_coord_field!(parse_u_attack_ul, anchors.u_attack_ul);
parse_coord_field!(parse_u_attack_lr, anchors.u_attack_lr);
parse_coord_field!(parse_options_ul, anchors.options_ul);
parse_coord_field!(parse_options_lr, anchors.options_lr);
parse_coord_field!(parse_worker_ul, anchors.worker_ul);
parse_coord_field!(parse_worker_lr, anchors.worker_lr);
parse_coord_field!(parse_chat_ul, anchors.chat_ul);
parse_coord_field!(parse_chat_lr, anchors.chat_lr);
parse_coord_field!(parse_beacon_ul, anchors.beacon_ul);
parse_coord_field!(parse_beacon_lr, anchors.beacon_lr);
parse_coord_field!(parse_power_bar_ul, anchors.power_bar_ul);
parse_coord_field!(parse_power_bar_lr, anchors.power_bar_lr);
parse_coord_field!(parse_money_ul, anchors.money_ul);
parse_coord_field!(parse_money_lr, anchors.money_lr);

fn parse_text_color(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_text_color(r, g, b, a);
    Ok(())
}

fn parse_border_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_border_color(r, g, b, a);
    Ok(())
}

fn parse_highlight_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_highlight_color(r, g, b, a);
    Ok(())
}

/// C++ ControlBarScheme `ScreenCreationRes` (ControlBarScheme.cpp field table):
/// the resolution the scheme authored its coordinates at; the scheme-manager
/// multiplier is screen_size / creation_res (ControlBarScheme.cpp:1124-1125).
fn parse_screen_creation_res(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (x, y) = parse_icoord2d(args)?;
    scheme.layout.screen_creation_res = ICoord2D { x, y };
    Ok(())
}

/// C++ `ControlBarScheme` `"Side"` field (`ControlBarScheme.cpp:60`,
/// `INI::parseAsciiString` at `INI.cpp:629-633`, `740-752`).
/// Missing token clears `side` to empty string to match `getNextAsciiString`.
fn parse_side(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
    scheme.skin.side = match args.first() {
        Some(token) => INI::parse_ascii_string(token)?,
        None => String::new(),
    };
    Ok(())
}

pub(super) const CONTROL_BAR_SCHEME_FIELDS: &[FieldParse<ControlBarScheme>] = &[
    FieldParse {
        token: "ScreenCreationRes",
        parse: parse_screen_creation_res,
    },
    FieldParse {
        token: "Side",
        parse: parse_side,
    },
    FieldParse {
        token: "ScreenWidth",
        parse: parse_screen_width,
    },
    FieldParse {
        token: "ScreenHeight",
        parse: parse_screen_height,
    },
    FieldParse {
        token: "SidePanelWidth",
        parse: parse_side_panel_width,
    },
    FieldParse {
        token: "SidePanelHeight",
        parse: parse_side_panel_height,
    },
    FieldParse {
        token: "ButtonPanelWidth",
        parse: parse_button_panel_width,
    },
    FieldParse {
        token: "ButtonPanelHeight",
        parse: parse_button_panel_height,
    },
    FieldParse {
        token: "CommandBarWidth",
        parse: parse_command_bar_width,
    },
    FieldParse {
        token: "CommandBarHeight",
        parse: parse_command_bar_height,
    },
    FieldParse {
        token: "ControlBarX",
        parse: parse_control_bar_x,
    },
    FieldParse {
        token: "ControlBarY",
        parse: parse_control_bar_y,
    },
    FieldParse {
        token: "ControlBarWidth",
        parse: parse_control_bar_width,
    },
    FieldParse {
        token: "ControlBarHeight",
        parse: parse_control_bar_height,
    },
    FieldParse {
        token: "MinimapX",
        parse: parse_minimap_x,
    },
    FieldParse {
        token: "MinimapY",
        parse: parse_minimap_y,
    },
    FieldParse {
        token: "MinimapWidth",
        parse: parse_minimap_width,
    },
    FieldParse {
        token: "MinimapHeight",
        parse: parse_minimap_height,
    },
    FieldParse {
        token: "PowerBarX",
        parse: parse_power_bar_x,
    },
    FieldParse {
        token: "PowerBarY",
        parse: parse_power_bar_y,
    },
    FieldParse {
        token: "PowerBarWidth",
        parse: parse_power_bar_width,
    },
    FieldParse {
        token: "PowerBarHeight",
        parse: parse_power_bar_height,
    },
    FieldParse {
        token: "MoneyDisplayX",
        parse: parse_money_display_x,
    },
    FieldParse {
        token: "MoneyDisplayY",
        parse: parse_money_display_y,
    },
    FieldParse {
        token: "MoneyDisplayWidth",
        parse: parse_money_display_width,
    },
    FieldParse {
        token: "MoneyDisplayHeight",
        parse: parse_money_display_height,
    },
    FieldParse {
        token: "GeneralExpBarX",
        parse: parse_general_exp_bar_x,
    },
    FieldParse {
        token: "GeneralExpBarY",
        parse: parse_general_exp_bar_y,
    },
    FieldParse {
        token: "GeneralExpBarWidth",
        parse: parse_general_exp_bar_width,
    },
    FieldParse {
        token: "GeneralExpBarHeight",
        parse: parse_general_exp_bar_height,
    },
    FieldParse {
        token: "ChatPanelX",
        parse: parse_chat_panel_x,
    },
    FieldParse {
        token: "ChatPanelY",
        parse: parse_chat_panel_y,
    },
    FieldParse {
        token: "QueueButtonImage",
        parse: parse_queue_button_image,
    },
    FieldParse {
        token: "BuildUpClockColor",
        parse: parse_build_up_clock_color,
    },
    FieldParse {
        token: "CommandBarBorderColor",
        parse: parse_command_bar_border_color,
    },
    FieldParse {
        token: "ButtonBorderBuildColor",
        parse: parse_button_border_build_color,
    },
    FieldParse {
        token: "ButtonBorderActionColor",
        parse: parse_button_border_action_color,
    },
    FieldParse {
        token: "ButtonBorderUpgradeColor",
        parse: parse_button_border_upgrade_color,
    },
    FieldParse {
        token: "ButtonBorderSystemColor",
        parse: parse_button_border_system_color,
    },
    FieldParse {
        token: "RightHUDImage",
        parse: parse_right_hud_image,
    },
    FieldParse {
        token: "OptionsButtonEnable",
        parse: parse_options_button_enable,
    },
    FieldParse {
        token: "OptionsButtonHightlited",
        parse: parse_options_button_hightlited,
    },
    FieldParse {
        token: "OptionsButtonPushed",
        parse: parse_options_button_pushed,
    },
    FieldParse {
        token: "OptionsButtonDisabled",
        parse: parse_options_button_disabled,
    },
    FieldParse {
        token: "IdleWorkerButtonEnable",
        parse: parse_idle_worker_button_enable,
    },
    FieldParse {
        token: "IdleWorkerButtonHightlited",
        parse: parse_idle_worker_button_hightlited,
    },
    FieldParse {
        token: "IdleWorkerButtonPushed",
        parse: parse_idle_worker_button_pushed,
    },
    FieldParse {
        token: "IdleWorkerButtonDisabled",
        parse: parse_idle_worker_button_disabled,
    },
    FieldParse {
        token: "BuddyButtonEnable",
        parse: parse_buddy_button_enable,
    },
    FieldParse {
        token: "BuddyButtonHightlited",
        parse: parse_buddy_button_hightlited,
    },
    FieldParse {
        token: "BuddyButtonPushed",
        parse: parse_buddy_button_pushed,
    },
    FieldParse {
        token: "BuddyButtonDisabled",
        parse: parse_buddy_button_disabled,
    },
    FieldParse {
        token: "BeaconButtonEnable",
        parse: parse_beacon_button_enable,
    },
    FieldParse {
        token: "BeaconButtonHightlited",
        parse: parse_beacon_button_hightlited,
    },
    FieldParse {
        token: "BeaconButtonPushed",
        parse: parse_beacon_button_pushed,
    },
    FieldParse {
        token: "BeaconButtonDisabled",
        parse: parse_beacon_button_disabled,
    },
    FieldParse {
        token: "GenBarButtonIn",
        parse: parse_gen_bar_button_in,
    },
    FieldParse {
        token: "GenBarButtonOn",
        parse: parse_gen_bar_button_on,
    },
    FieldParse {
        token: "ToggleButtonUpIn",
        parse: parse_toggle_button_up_in,
    },
    FieldParse {
        token: "ToggleButtonUpOn",
        parse: parse_toggle_button_up_on,
    },
    FieldParse {
        token: "ToggleButtonUpPushed",
        parse: parse_toggle_button_up_pushed,
    },
    FieldParse {
        token: "ToggleButtonDownIn",
        parse: parse_toggle_button_down_in,
    },
    FieldParse {
        token: "ToggleButtonDownOn",
        parse: parse_toggle_button_down_on,
    },
    FieldParse {
        token: "ToggleButtonDownPushed",
        parse: parse_toggle_button_down_pushed,
    },
    FieldParse {
        token: "GeneralButtonEnable",
        parse: parse_general_button_enable,
    },
    FieldParse {
        token: "GeneralButtonHightlited",
        parse: parse_general_button_hightlited,
    },
    FieldParse {
        token: "GeneralButtonPushed",
        parse: parse_general_button_pushed,
    },
    FieldParse {
        token: "GeneralButtonDisabled",
        parse: parse_general_button_disabled,
    },
    FieldParse {
        token: "UAttackButtonEnable",
        parse: parse_u_attack_button_enable,
    },
    FieldParse {
        token: "UAttackButtonHightlited",
        parse: parse_u_attack_button_hightlited,
    },
    FieldParse {
        token: "UAttackButtonPushed",
        parse: parse_u_attack_button_pushed,
    },
    FieldParse {
        token: "MinMaxButtonEnable",
        parse: parse_min_max_button_enable,
    },
    FieldParse {
        token: "MinMaxButtonHightlited",
        parse: parse_min_max_button_hightlited,
    },
    FieldParse {
        token: "MinMaxButtonPushed",
        parse: parse_min_max_button_pushed,
    },
    FieldParse {
        token: "MinMaxUL",
        parse: parse_min_max_ul,
    },
    FieldParse {
        token: "MinMaxLR",
        parse: parse_min_max_lr,
    },
    FieldParse {
        token: "GeneralUL",
        parse: parse_general_ul,
    },
    FieldParse {
        token: "GeneralLR",
        parse: parse_general_lr,
    },
    FieldParse {
        token: "UAttackUL",
        parse: parse_u_attack_ul,
    },
    FieldParse {
        token: "UAttackLR",
        parse: parse_u_attack_lr,
    },
    FieldParse {
        token: "OptionsUL",
        parse: parse_options_ul,
    },
    FieldParse {
        token: "OptionsLR",
        parse: parse_options_lr,
    },
    FieldParse {
        token: "WorkerUL",
        parse: parse_worker_ul,
    },
    FieldParse {
        token: "WorkerLR",
        parse: parse_worker_lr,
    },
    FieldParse {
        token: "ChatUL",
        parse: parse_chat_ul,
    },
    FieldParse {
        token: "ChatLR",
        parse: parse_chat_lr,
    },
    FieldParse {
        token: "BeaconUL",
        parse: parse_beacon_ul,
    },
    FieldParse {
        token: "BeaconLR",
        parse: parse_beacon_lr,
    },
    FieldParse {
        token: "PowerBarUL",
        parse: parse_power_bar_ul,
    },
    FieldParse {
        token: "PowerBarLR",
        parse: parse_power_bar_lr,
    },
    FieldParse {
        token: "MoneyUL",
        parse: parse_money_ul,
    },
    FieldParse {
        token: "MoneyLR",
        parse: parse_money_lr,
    },
    FieldParse {
        token: "CommandMarkerImage",
        parse: parse_command_marker_image,
    },
    FieldParse {
        token: "ExpBarForegroundImage",
        parse: parse_exp_bar_foreground_image,
    },
    FieldParse {
        token: "PowerPurchaseImage",
        parse: parse_power_purchase_image,
    },
    FieldParse {
        token: "GenArrow",
        parse: parse_gen_arrow,
    },
    FieldParse {
        token: "ChatPanelWidth",
        parse: parse_chat_panel_width,
    },
    FieldParse {
        token: "ChatPanelHeight",
        parse: parse_chat_panel_height,
    },
    FieldParse {
        token: "BeaconPanelX",
        parse: parse_beacon_panel_x,
    },
    FieldParse {
        token: "BeaconPanelY",
        parse: parse_beacon_panel_y,
    },
    FieldParse {
        token: "BeaconPanelWidth",
        parse: parse_beacon_panel_width,
    },
    FieldParse {
        token: "BeaconPanelHeight",
        parse: parse_beacon_panel_height,
    },
    FieldParse {
        token: "PopupMessageX",
        parse: parse_popup_message_x,
    },
    FieldParse {
        token: "PopupMessageY",
        parse: parse_popup_message_y,
    },
    FieldParse {
        token: "PopupMessageWidth",
        parse: parse_popup_message_width,
    },
    FieldParse {
        token: "PopupMessageHeight",
        parse: parse_popup_message_height,
    },
    FieldParse {
        token: "BackgroundImage",
        parse: parse_background_image,
    },
    FieldParse {
        token: "ButtonLayout",
        parse: parse_button_layout,
    },
    FieldParse {
        token: "FontName",
        parse: parse_font_name,
    },
    FieldParse {
        token: "FontSize",
        parse: parse_font_size,
    },
    FieldParse {
        token: "TextColor",
        parse: parse_text_color,
    },
    FieldParse {
        token: "BorderColor",
        parse: parse_border_color,
    },
    FieldParse {
        token: "HighlightColor",
        parse: parse_highlight_color,
    },
];

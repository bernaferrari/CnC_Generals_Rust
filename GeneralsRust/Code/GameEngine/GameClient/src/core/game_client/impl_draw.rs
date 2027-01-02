// GameClient draw/display presentation helpers.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

/// Counts for the live InGameUI postDraw / Drawable::drawIconUI submit.
///
/// C++ InGameUI.cpp:1571 preDraw (floating text) and :3426 postDraw
/// (messages, military subtitle, superweapon timers) plus
/// Drawable::drawIconUI health/pips/chevrons/construct%.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveInGameHudDrawCounts {
    pub messages: u32,
    pub military_subtitles: u32,
    pub superweapon_timers: u32,
    pub floating_texts: u32,
    pub icon_overlays: u32,
}

impl LiveInGameHudDrawCounts {
    pub fn total(self) -> u32 {
        self.messages
            + self.military_subtitles
            + self.superweapon_timers
            + self.floating_texts
            + self.icon_overlays
    }
}

impl GameClient {
    /// One receiving frame admission, independent of the standalone Core world.
    pub fn admit_draw_icon_ui(&mut self, enabled: bool) {
        self.render.receiving_draw_icon_ui = enabled;
    }

    /// Use the completed display camera for this world's drawable post-draw.
    pub fn admit_drawable_icon_camera(
        &mut self,
        projection: game_engine::common::message_stream::ScreenProjectionCamera,
        zoom: f32,
        fx_pitch: f32,
    ) {
        self.render.drawable_icon_camera = Some(crate::drawable::drawable::DrawableIconCamera::new(
            projection, zoom, fx_pitch,
        ));
    }

    /// This client's loading screen with the services it uses.
    pub fn load_screen<'a>(
        &'a mut self,
        audio: &'a mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> crate::gui::load_screen::LoadScreen<'a> {
        crate::gui::load_screen::LoadScreen {
            state: &mut self.loading.load_screen,
            campaign: &self.shell.campaign_manager,
            generals: self.shell.menu_manager.challenge_generals(),
            audio,
        }
    }

    fn draw_drawable_icon_ui(&mut self) {
        // This traversal does not dispatch UI input; all nested icon/text
        // gates observe this receiving UI's current hover for the same draw.
        let hovered = self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .map(|ui| ui.hovered_object_id())
            .filter(|id| *id != 0);
        let mut text_ids = Vec::new();
        for (id, drawable) in self.drawables.drawable_map.iter_mut() {
            if let Some(basic) = drawable
                .as_any_mut()
                .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
            {
                let hovered = hovered.is_some() && basic.get_object_id() == hovered;
                basic.admit_presentation_moused_over(hovered);
            }
            if drawable.is_visible() {
                if let Some(basic) = drawable
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                {
                    basic.draw_icon_ui_with_camera(
                        self.render.receiving_draw_icon_ui,
                        self.render.drawable_icon_camera.as_ref(),
                    );
                } else {
                    drawable.draw_icon_ui();
                }
                if let Some(basic) =
                    drawable.downcast_ref::<crate::drawable::drawable::BasicDrawable>()
                {
                    if basic.overlay_data.queue_ui_text {
                        text_ids.push(*id);
                    }
                }
            }
        }
        for id in text_ids {
            self.add_text_bearing_drawable(id);
        }
    }

    pub fn last_live_ingame_hud_draw(&self) -> LiveInGameHudDrawCounts {
        self.render.last_live_ingame_hud_draw
    }

    /// Queue already-packed InGameUI HUD + icon overlays onto the live UIRenderer.
    ///
    /// Called from the presentation-shell / host present path so
    /// `flush_ui_to_frame` submits them after the 3D scene (C++ postDraw).
    pub fn draw_live_ingame_hud(&mut self, frame: u32) -> LiveInGameHudDrawCounts {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.expire_hud_messages(frame);
        }
        let mut counts = LiveInGameHudDrawCounts::default();
        self.draw_ingame_post_draw_hud(frame, &mut counts);
        self.draw_drawable_icon_overlays(&mut counts);
        let _ = self.flush_text_bearing_drawables();
        self.render.last_live_ingame_hud_draw = counts;
        counts
    }

    fn draw_ingame_post_draw_hud(&mut self, frame: u32, counts: &mut LiveInGameHudDrawCounts) {
        use crate::display::view::{Point3, with_tactical_view_ref};
        use crate::gui::ingame_ui::argb_to_rgba;
        use glam::Vec2;

        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        ui.live_hud.step(frame);
        ui.play_typing_sounds();
        let floating = ui.floating_texts.clone();
        let world_anims = ui.world_anims.clone();
        counts.messages = ui.hud_messages().len() as u32;
        counts.military_subtitles = u32::from(ui.live_hud.has_military_subtitle());
        counts.superweapon_timers = ui.superweapon_timers.len() as u32;
        counts.floating_texts = floating.len() as u32;

        let floating_clear: Vec<_> = floating
            .iter()
            .map(|text| {
                let pos = text.position;
                self.get_shroud_status_for_player(
                    self.local_player_id(),
                    &crate::system::Coord3D::new(pos[0], pos[1], pos[2]),
                ) == ShroudStatus::Clear
            })
            .collect();
        let animation_logic_frame = self.effects.owned_world_animations.logic_frame;
        let prepared_animations: Vec<_> = world_anims
            .iter()
            .map(|animation| {
                let pos = self
                    .effects.owned_world_animations
                    .prepare_draw(animation, animation_logic_frame)?;
                (self.get_shroud_status_for_player(
                    self.local_player_id(),
                    &crate::system::Coord3D::new(pos[0], pos[1], pos[2]),
                ) == ShroudStatus::Clear)
                    .then_some(pos)
            })
            .collect();
        if let Some(renderer) = self.ui.ui_renderer.as_mut() {
            let (screen_w, screen_h) = renderer.screen_size();
            let screen_w = if screen_w == 0 {
                1024.0
            } else {
                screen_w as f32
            };
            let screen_h = if screen_h == 0 {
                768.0
            } else {
                screen_h as f32
            };

            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                let named = ui.live_hud.named_timers(frame);
                let style = ui.live_hud.countdown_style();
                renderer.paint_screen_hud(|renderer| {
                    // C++ InGameUI::postDraw messages (InGameUI.cpp:3429-3458).
                    let mut y = 10.0;
                    for line in ui.hud_messages() {
                        // C++ dropColor=black with fill alpha; W3DDisplayString::draw uses +1,+1.
                        let color = argb_to_rgba(line.color);
                        let drop = [0.0, 0.0, 0.0, color[3]];
                        let _ = renderer.draw_text_simple(&line.text, Vec2::new(11.0, y + 1.0), 10.0, drop);
                        let _ = renderer.draw_text_simple(&line.text, Vec2::new(10.0, y), 10.0, color);
                        y += 14.0;
                    }

                    // C++ military subtitle (InGameUI.cpp:3461-3484).
                    ui.live_hud.paint_military_subtitle(renderer, (screen_w, screen_h));

                    // C++ named timers (InGameUI.cpp:3699-3784). They and the superweapon
                    // timers have places of their own.
                    let (x, y) = style.named_timer_position;
                    let (x, mut y) = (x * screen_w, y * screen_h);
                    for (text, color, ready) in &named {
                        let size = if *ready {
                            style.named_timer_ready_point_size
                        } else {
                            style.named_timer_normal_point_size
                        };
                        let _ = renderer.draw_text_simple(text, Vec2::new(x, y), size, argb_to_rgba(*color));
                        y -= 12.0;
                    }

                    // C++ superweapon timers (InGameUI.cpp:3487-3678).
                    let (x, y) = style.superweapon_position;
                    let (x, mut y) = (x * screen_w, y * screen_h);
                    for timer in &ui.superweapon_timers {
                        let (color, size) = ui.live_hud.superweapon_style(frame, timer.ready);
                        let line = format!("{} {}", timer.name, timer.countdown);
                        let _ = renderer.draw_text_simple(&line, Vec2::new(x, y), size, color);
                        y += 16.0;
                    }
                });
            }

            // C++ InGameUI::drawFloatingText (InGameUI.cpp:5082-5115).
            for (text, clear) in floating.iter().zip(&floating_clear) {
                let alpha = text.alpha_at(self.frame);
                if alpha == 0 || !clear {
                    continue;
                }
                let [x, y, z] = text.position;
                let Some(screen) = with_tactical_view_ref(|view| {
                    view.world_to_screen(&Point3::new(x, y, z))
                        .map(|pt| (pt.x as f32, pt.y as f32 - text.rise_at(self.frame)))
                }) else {
                    continue;
                };
                let (r, g, b, _) = text.color;
                let color = [r, g, b, alpha].map(|channel| f32::from(channel) / 255.0);
                let drop = [0.0, 0.0, 0.0, color[3]];
                let char_w = 8.0 * 0.6;
                let x = screen.0 - text.text.len() as f32 * char_w * 0.5;
                let _ = renderer.draw_text_simple(&text.text, Vec2::new(x + 1.0, screen.1 + 1.0), 8.0, drop);
                let _ = renderer.draw_text_simple(&text.text, Vec2::new(x, screen.1), 8.0, color);
            }

            // C++ InGameUI::updateAndDrawWorldAnimations (InGameUI.cpp:5323-5418).
            let mut badges = Vec::new();
            let zoom_scale = if world_anims.is_empty() {
                1.0
            } else {
                with_tactical_view_ref(|view| {
                    let zoom = view.zoom();
                    if zoom > 0.0 {
                        view.max_zoom() / zoom
                    } else {
                        1.0
                    }
                })
            };
            for (animation, prepared) in world_anims.iter().zip(&prepared_animations) {
                let Some(pos) = *prepared else {
                    continue;
                };
                let world = Point3::new(pos[0], pos[1], pos[2]);
                let alpha = self
                    .effects.owned_world_animations
                    .visible_alpha(animation, animation_logic_frame);
                let Some(screen) = with_tactical_view_ref(|view| view.world_to_screen(&world))
                else {
                    continue;
                };
                let owner = &mut self.effects.owned_world_animations;
                if owner.promotion_template.as_deref() == Some(animation.template.as_str()) {
                    let Some(def) = owner.definitions.get(&animation.template) else { continue };
                    let Some(image) = def.frames.iter().flatten()
                        .find_map(|name| owner.images.find_image_by_name(name)) else { continue };
                    if let Some((rect, opacity)) = world_animation_draw_geometry(
                        screen.x as f32,
                        screen.y as f32,
                        image.get_image_width(),
                        image.get_image_height(),
                        zoom_scale,
                        alpha,
                    ) && opacity > 0.0
                    {
                        owner.group_promotion(&mut badges, animation, rect, def.period());
                    }
                    continue;
                }
                self.effects.owned_world_animations.draw(
                    animation,
                    screen.x as f32,
                    screen.y as f32,
                    zoom_scale,
                    alpha,
                    animation_logic_frame,
                    renderer,
                );
            }
            self.effects.owned_world_animations
                .draw_promotions(badges, zoom_scale, renderer);

            // C++ W3DMouse.cpp:565-567 / Mouse.cpp:963-1023 — tooltip after delay.
            if let Some(mouse) = self.subsystem_manager.input_mouse.as_mut() {
                crate::gui::ui_globals::tick_cursor_tooltip_from_mouse(mouse);
                let _ = crate::gui::ui_globals::submit_cursor_tooltip_from_mouse(renderer, mouse);
            }
        };
    }

    fn draw_drawable_icon_overlays(&mut self, counts: &mut LiveInGameHudDrawCounts) {
        use crate::drawable::drawable::health_bar_colors;
        use crate::gui::ui_renderer::UIRect;
        use glam::Vec2;

        if self.render.drawable_icon_camera.as_ref().is_some_and(|camera| camera.fx_pitch < 0.0) {
            return;
        }

        let drawables = &mut self.drawables.state;
        let overlays = drawables
            .drawable_map
            .values_mut()
            .filter(|drawable| drawable.is_visible())
            .filter_map(|drawable| drawable.downcast_mut::<BasicDrawable>())
            .filter(|basic| {
                let overlay = &basic.overlay_data;
                !basic.icon_ui_hidden_by_shroud()
                    && overlay.visible
                    && (overlay.health_region.is_some()
                        || overlay.construct_center.is_some()
                        || overlay.caption.as_ref().is_some_and(|c| !c.is_empty()))
            });

        let display_facts = self.scripts.display.fx().draw_facts();
        let mut animated = Vec::new();
        counts.icon_overlays = 0;
        if let Some(renderer) = self.ui.ui_renderer.as_mut() {
            for drawable in overlays {
                counts.icon_overlays += 1;
                let overlay = &drawable.overlay_data;
                let Some(region) = overlay.health_region else {
                    draw_cpp_construct_percent(renderer, overlay);
                    draw_cpp_drawable_caption(renderer, overlay);
                    continue;
                };
                let bar_x = region.lo.x as f32;
                let bar_y = region.lo.y as f32;
                let bar_w = region.width().max(1) as f32;
                let bar_h = region.height().max(3) as f32;

                if overlay.health_bar_visible && overlay.health_ratio > 0.0 {
                    let (fill, outline) = if overlay.health_fill[3] > 0.0 {
                        (overlay.health_fill, overlay.health_outline)
                    } else {
                        health_bar_colors(overlay.health_ratio, false, false, false)
                    };
                    let _ = renderer.draw_rect_outline_with_scissor(
                        UIRect::new(bar_x, bar_y, bar_w, bar_h),
                        1.0,
                        outline,
                        None,
                    );
                    let _ = renderer.draw_rect_with_scissor(
                        UIRect::new(
                            bar_x + 1.0,
                            bar_y + 1.0,
                            (bar_w - 2.0) * overlay.health_ratio,
                            bar_h - 2.0,
                        ),
                        fill,
                        None,
                    );
                }

                draw_cpp_construct_percent(renderer, overlay);

                if overlay.veterancy_level > 0 {
                    if let Some(name) =
                        crate::drawable::drawable::BasicDrawable::veterancy_image_name(
                            overlay.veterancy_level,
                        )
                    {
                        // C++ Drawable.cpp:3785-3818 — one SCVeter1/2/3 image
                        // anchored at the health-box right edge + (1,1).
                        // SCALE_ICONS_WITH_ZOOM_ML is off in retail ZH, so
                        // objScale is 1.0 (native mapped-image size).
                        crate::display::image::draw_mapped_image(
                            renderer,
                            &display_facts,
                            name,
                            [1.0; 4],
                            |(width, height)| {
                                let x = (bar_x + bar_w).round() as i32 + 1;
                                let y = bar_y.round() as i32 + 1;
                                [x, y, x + width.max(1), y + height.max(1)]
                            },
                        );
                    }
                }

                if overlay.show_ammo && overlay.ammo_total > 0 {
                    let pip = 8.0;
                    let pip_y = bar_y + bar_h + 2.0;
                    for i in 0..overlay.ammo_total.min(12) {
                        let filled = i < overlay.ammo_full;
                        let name = if filled {
                            "SCPAmmoFull"
                        } else {
                            "SCPAmmoEmpty"
                        };
                        let x = bar_x + (i as f32) * (pip + 1.0);
                        let drew = crate::display::image::draw_mapped_image(
                            renderer,
                            &display_facts,
                            name,
                            [1.0; 4],
                            |_| [x as i32, pip_y as i32, (x + pip) as i32, (pip_y + pip) as i32],
                        );
                        if !drew {
                            let color = if filled {
                                [0.95, 0.85, 0.2, 1.0]
                            } else {
                                [0.25, 0.25, 0.25, 0.8]
                            };
                            let _ = renderer.draw_rect_with_scissor(
                                UIRect::new(x, pip_y, 3.0, 3.0),
                                color,
                                None,
                            );
                        }
                    }
                }

                if overlay.show_contained && overlay.contained_total > 0 {
                    let pip = 8.0;
                    let pip_y = bar_y + bar_h + 12.0;
                    for i in 0..overlay.contained_total.min(12) {
                        let filled = i < overlay.contained_full;
                        let infantry = i < overlay.contained_infantry_count;
                        let name = if filled { "SCPPipFull" } else { "SCPPipEmpty" };
                        let x = bar_x + (i as f32) * (pip + 1.0);
                        let tint = if !filled {
                            [1.0; 4]
                        } else if infantry {
                            [0.0, 1.0, 0.0, 1.0] // C++ INFANTRY_COLOR GameMakeColor(0,255,0,255)
                        } else {
                            [0.0, 0.0, 1.0, 1.0] // C++ NON_INFANTRY_COLOR GameMakeColor(0,0,255,255)
                        };
                        let drew = crate::display::image::draw_mapped_image(
                            renderer,
                            &display_facts,
                            name,
                            tint,
                            |_| [x as i32, pip_y as i32, (x + pip) as i32, (pip_y + pip) as i32],
                        );
                        if !drew {
                            let color = if !filled {
                                [0.25, 0.25, 0.25, 0.8]
                            } else if infantry {
                                [0.2, 0.85, 0.2, 1.0]
                            } else {
                                [0.2, 0.45, 0.95, 1.0]
                            };
                            let _ = renderer.draw_rect_with_scissor(
                                UIRect::new(x, pip_y, 3.0, 3.0),
                                color,
                                None,
                            );
                        }
                    }
                }

                draw_cpp_drawable_caption(renderer, overlay);

                // Keep the second pass in drawable order without cloning captions
                // or looking drawables up again for each animated icon.
                if overlay.show_healing
                    || overlay.show_disabled
                    || overlay.show_bombed
                    || overlay.show_enthusiastic
                    || overlay.show_emoticon
                {
                    animated.push((drawable, region));
                }
            }

            let templates = &self.effects.owned_world_animations.icon_templates;
            for (drawable, region) in animated {
                use crate::drawable::drawable::IconType;
                let mut draw_icon = |drawable: &mut BasicDrawable,
                                     kind,
                                     renderer: &mut crate::gui::UIRenderer,
                                     random: &mut game_engine::common::random_value::RandomState| {
                    if let Some(icon) = drawable.hud_icon_for_draw(
                        kind, &drawables.anim2d, templates, random,
                    ) {
                        icon.draw_above_health_bar(
                            &region, kind, templates, self.ui.receiving_ui_images.as_mut(), renderer,
                        );
                    }
                };
                if drawable.overlay_data.show_healing {
                    let heal = match drawable.overlay_data.healing_icon_type {
                        1 => IconType::StructureHeal,
                        2 => IconType::VehicleHeal,
                        _ => IconType::DefaultHeal,
                    };
                    draw_icon(drawable, heal, renderer, &mut self.client_random);
                }
                draw_overlay_anim2d_icons(renderer, &drawable.overlay_data, &mut self.client_random);
                if drawable.overlay_data.show_disabled {
                    draw_icon(drawable, IconType::Disabled, renderer, &mut self.client_random);
                }
            }
        } else {
            counts.icon_overlays = overlays.count() as u32;
        }
    }
}

fn draw_cpp_construct_percent(
    renderer: &mut crate::gui::ui_renderer::UIRenderer,
    overlay: &crate::drawable::drawable::DrawableOverlayData,
) {
    if let Some((center, text)) = overlay.construct_center.zip(overlay.construct_text.as_deref()) {
        renderer.draw_construction_label(glam::Vec2::new(center.x as f32, center.y as f32), text);
    }
}

/// C++ `Anim2D::draw` for remaining drawable HUD icons (`Drawable.cpp` bomb/enthusiastic/emoticon).
fn draw_overlay_anim2d_icons(
    renderer: &mut crate::gui::ui_renderer::UIRenderer,
    overlay: &crate::drawable::drawable::DrawableOverlayData,
    client_random: &mut game_engine::common::random_value::RandomState,
) {
    use crate::drawable::drawable::{Anim2DIcon, ICoord2D, Vector3};
    use crate::gui::ui_renderer::UIRect;

    let Some(region) = overlay.health_region else {
        return;
    };
    let bar_w = region.width().max(1) as f32;
    let bar_h = region.height().max(1) as f32;
    let lo = region.lo;
    let hi = ICoord2D::new(region.lo.x + region.width(), region.lo.y + region.height());

    let mut try_icon = |renderer: &mut crate::gui::UIRenderer,
                        template: &str,
                        x: f32,
                        y: f32,
                        size: f32,
                        fallback: [f32; 4]| {
        if let Ok(icon) = Anim2DIcon::from_template_name(template, client_random) {
            icon.render(
                Vector3::new(x, y, 0.0),
                Vector3::new(size.max(1.0), size.max(1.0), 0.0),
                renderer,
            );
            return;
        }

        let _ = renderer.draw_rect_with_scissor(
            UIRect::new(x, y, size.max(4.0), size.max(4.0)),
            fallback,
            None,
        );
    };

    if overlay.show_bombed {
        let (name, scale) = match overlay.bomb_type {
            2 => ("BombRemote", 0.65),
            3 => ("CarBomb", 0.5),
            _ => ("BombTimed", 0.65),
        };
        let size = bar_w * scale;
        let x = lo.x as f32 + bar_w * 0.5 - size * 0.5;
        let y = lo.y as f32 + bar_h * 0.5 + 5.0;
        try_icon(renderer, name, x, y, size, [1.0, 0.75, 0.1, 0.95]);
        if overlay.bomb_type == 1 {
            try_icon(renderer, "BombRemote", x, y, size, [1.0, 0.45, 0.1, 0.95]);
        }
    }
    if overlay.show_enthusiastic {
        let name = if overlay.show_subliminal {
            "Subliminal"
        } else {
            "Enthusiastic"
        };
        let size = bar_w * 0.5;
        let x = lo.x as f32 + bar_w * 0.25 - size * 0.5;
        let y = hi.y as f32 + size * 0.25;
        try_icon(renderer, name, x, y, size, [1.0, 0.9, 0.2, 0.95]);
    }
    if overlay.show_emoticon {
        let size = bar_w * 0.3;
        let x = lo.x as f32 + bar_w * 0.5 - size * 0.5;
        let y = hi.y as f32 - size;
        try_icon(renderer, "Emoticon", x, y, size, [1.0, 0.75, 0.85, 0.95]);
    }
}

/// C++ `Drawable::drawCaption` (Drawable.cpp:3737-3768).
fn draw_cpp_drawable_caption(
    renderer: &mut crate::gui::ui_renderer::UIRenderer,
    overlay: &crate::drawable::drawable::DrawableOverlayData,
) {
    use crate::display::view::{Point3, with_tactical_view_ref};
    use crate::gui::ui_renderer::UIRect;
    use glam::Vec2;

    let Some(caption) = overlay.caption.as_deref().filter(|c| !c.is_empty()) else {
        return;
    };
    let Some(world) = overlay.caption_world.map(|p| Point3::new(p[0], p[1], p[2])) else {
        return;
    };
    let Some(screen) = with_tactical_view_ref(|view| {
        view.world_to_screen(&world)
            .map(|pt| (pt.x as f32, pt.y as f32))
    }) else {
        return;
    };
    // C++ constructor defaults (InGameUI.cpp:1017-1020): Arial 10 white.
    let point_size = 10.0;
    let color_u32 = 0xFFFF_FFFFu32;
    let a = ((color_u32 >> 24) & 0xFF) as f32 / 255.0;
    let r = ((color_u32 >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color_u32 >> 8) & 0xFF) as f32 / 255.0;
    let b = (color_u32 & 0xFF) as f32 / 255.0;
    let rgba = [r, g, b, a];
    let char_w = point_size * 0.6;
    let text_w = caption.len() as f32 * char_w;
    let text_h = point_size;
    let x = screen.0 - text_w * 0.5;
    let y = screen.1;
    let _ = renderer.draw_rect(
        UIRect::new(x - 1.0, y - 1.0, text_w + 2.0, text_h + 2.0),
        [0.0, 0.0, 0.0, 125.0 / 255.0],
        0.0,
    );
    let _ = renderer.draw_rect_outline(
        UIRect::new(x - 1.0, y - 1.0, text_w + 2.0, text_h + 2.0),
        1.0,
        [20.0 / 255.0, 20.0 / 255.0, 20.0 / 255.0, 1.0],
        0.0,
    );
    let _ = renderer.draw_text_simple(
        caption,
        Vec2::new(x + 1.0, y + 1.0),
        point_size,
        [0.0, 0.0, 0.0, a],
    );
    let _ = renderer.draw_text_simple(caption, Vec2::new(x, y), point_size, rgba);
}


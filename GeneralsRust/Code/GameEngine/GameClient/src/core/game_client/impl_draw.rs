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
        self.receiving_draw_icon_ui = enabled;
    }

    /// Use the completed display camera for this world's drawable post-draw.
    pub fn admit_drawable_icon_camera(
        &mut self,
        projection: game_engine::common::message_stream::TranslatorPickCamera,
        zoom: f32,
        fx_pitch: f32,
    ) {
        self.drawable_icon_camera = Some(crate::drawable::drawable::DrawableIconCamera::new(
            projection, zoom, fx_pitch,
        ));
    }

    pub fn draw_display(&mut self) -> GameClientResult<()> {
        self.draw_display_with_window_owner()
    }

    fn draw_logic_frame_snapshot(&self) -> u32 {
        self.visual_world
            .as_ref()
            .map(|visual| visual.world_services().logic_frame())
            .unwrap_or_else(|| TheGameLogic::get_frame())
    }

    /// W3DDisplay freeze/sync/updateViews/particles CPU phases for this client.
    pub(crate) fn run_dual_world_cpu_phases(&mut self) {
        let logic_frame = self.draw_logic_frame_snapshot();
        let object_draws = self
            .visual_world
            .as_ref()
            .map(|visual| visual.object_draw_port());
        crate::display::client_draw_schedule::run_dual_world_cpu_phases(
            &mut self.draw_schedule,
            &self.tactical_view,
            self.frame,
            logic_frame,
            object_draws.as_ref(),
        );
    }

    fn draw_display_with_window_owner(&mut self) -> GameClientResult<()> {
        self.run_dual_world_cpu_phases();
        let logic_frame = self.draw_logic_frame_snapshot();
        let smudge_manager = self.ensure_smudge_manager();
        let snow = self.snow_render_state();
        if let Some(world) = self
            .visual_world
            .as_ref()
            .map(|visual| std::sync::Arc::clone(visual.world_services()))
        {
            self.drawables.tracer_ray.lock_tracers().update(logic_frame);
            crate::effects::ray_effect_system::update_ray_effects_in_world(&world, logic_frame);
        }
        let tracer_meshes = self.drawables.tracer_ray.lock_tracers().gpu_meshes();
        let live_rays = self.drawables.tracer_ray.lock_rays().live_effects();
        let tracer_ray_input = crate::effects::particle_renderer::TracerRayFxRenderInput {
            tracer_meshes: &tracer_meshes,
            rays: &live_rays,
        };
        let terrain = self
            .visual_world
            .as_ref()
            .map(|visual| std::sync::Arc::clone(visual.world_services().terrain()));
        let particle_ground_height = terrain.as_ref().map(|terrain| {
            let terrain = std::sync::Arc::clone(terrain);
            move |x: f32, y: f32| {
                terrain
                    .read()
                    .ok()
                    .map(|terrain| terrain.get_ground_height(x, y, None))
            }
        });
        let particle_ground_height = particle_ground_height
            .as_ref()
            .map(|ground| ground as &crate::effects::particle_renderer::ParticleGroundHeight<'_>);
        if let Some(display) = &self.subsystem_manager.display {
            display
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .draw_with_snow_owned(
                    &snow,
                    self.script_display.fx_mut(),
                    self.ui_renderer.as_mut(),
                    Some(&self.window_manager_owner),
                    self.subsystem_manager.in_game_ui.as_ref(),
                    self.frame,
                    logic_frame,
                    &mut self.drawable_manager,
                    &mut self.render_bridge,
                    &self.drawables.state.fx,
                    &self.drawables.state.projected_decals.manager,
                    &mut self.client_random,
                    Some(&tracer_ray_input),
                    self.drawables.particles.as_mut(),
                    particle_ground_height,
                    &smudge_manager,
                )?;
        }
        Ok(())
    }

    /// All callbacks and presentation reborrow this operation sequentially.
    /// Borrow this client's load-screen runtime (hooks + residual peels).
    pub fn load_screen_runtime_state_mut(
        &mut self,
    ) -> &mut crate::gui::load_screen::LoadScreenRuntime {
        &mut self.load_screen_runtime
    }

    pub fn load_screen_runtime_mut<'a>(
        &'a mut self,
        menu_audio: &'a mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> crate::gui::load_screen::LoadScreenOperation<'a> {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        crate::gui::load_screen::LoadScreenOperation {
            state: &mut self.load_screen_runtime,
            windows: &self.window_manager_owner,
            first_load: &mut self.shell_game_first_load,
            renderer: self.ui_renderer.as_mut(),
            message_stream: &mut self.message_stream,
            client_fx: &self.drawables.fx,
            projected_decals: &self.drawables.projected_decals.manager,
client_random: &mut self.client_random,
            effects: crate::gui::game_window::WindowEventEffects {
                cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
                control_bar_observation: None,
                menu_audio: Some(menu_audio),
                input_provenance:
                    crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                standalone_view: None,
                client_frame: Some(self.frame),
                logic_frame: None,
                ui: self.subsystem_manager.in_game_ui.as_mut(),
                payloads: Default::default(),
                pending_window_callbacks: Default::default(),
                diplomacy_world: None,
                manager: None,
                menus: Some(self.menu_manager.receiving_menus(self.input_authority)),
                ime: Some(&mut self.ime),
                window_manager_owner: Some(&self.window_manager_owner),
                selected_window: None,
                lent_windows: Vec::new(),
                emitted_messages: &mut self.load_screen_messages,
                pending_control_bar_clicks: None,
                campaign_manager: Some(&mut self.campaign_manager),
                main_menu: Some(&mut self.main_menu),
                menu_world: None,
                menu_host: Some(&mut self.menu_host),
                script_display: Some(&mut self.script_display),
                window_videos: Some(&mut self.window_videos.loading),
                pending_main_menu_actions: Vec::new(),
            },
        }
    }
    pub fn window_video_manager_mut(
        &mut self,
    ) -> &mut crate::gui::window_video_manager::WindowVideoManager {
        &mut self.window_videos.in_game
    }
    pub fn control_bar_window_videos_mut(
        &mut self,
    ) -> &mut crate::gui::window_video_manager::WindowVideoManager {
        &mut self.window_videos.control_bar
    }
    pub fn play_radar_movie(&mut self, name: &str) -> bool {
        crate::gui::window_video_manager::play_radar_movie_for_owner(
            &self.window_manager_owner,
            &mut self.window_videos.in_game,
            name,
        )
    }

    pub fn split_load_screen_runtime_and_pump<'a>(
        &'a mut self,
        menu_audio: &'a mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> (
        crate::gui::load_screen::LoadScreenOperation<'_>,
        crate::gui::load_screen::LoadScreenPresentationPump<'_>,
    ) {
        self.split_load_screen_services(menu_audio)
    }
    pub fn split_load_screen_services<'a>(
        &'a mut self,
        menu_audio: &'a mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> (
        crate::gui::load_screen::LoadScreenOperation<'_>,
        crate::gui::load_screen::LoadScreenPresentationPump<'_>,
    ) {
        let pump = crate::gui::load_screen::LoadScreenPresentationPump::for_display(
            self.subsystem_manager.display.as_ref(),
        );
        (self.load_screen_runtime_mut(menu_audio), pump)
    }
    fn draw_drawable_icon_ui(&mut self) {
        // This traversal does not dispatch UI input; all nested icon/text
        // gates observe this receiving UI's current hover for the same draw.
        let hovered = self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .map(|ui| ui.get_moused_over_drawable_id());
        let mut text_ids = Vec::new();
        for (id, drawable) in self.drawables.drawable_map.iter_mut() {
            let group = if self.input_authority == ClientInputAuthority::StandaloneCore {
                Some(drawable.get_object_id().and_then(|id| self.message_stream.control_group_for_object(id).flatten()))
            } else {
                None
            };
            if let Some(basic) = drawable
                .as_any_mut()
                .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
            {
                basic.admit_presentation_moused_over(hovered == Some(id.0));
            }
            if drawable.is_visible() {
                if let Some(basic) = drawable
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                {
                    basic.draw_icon_ui_with_group_and_camera(
                        self.receiving_draw_icon_ui,
                        group,
                        self.drawable_icon_camera.as_ref(),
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
        self.last_live_ingame_hud_draw
    }

    /// Queue already-packed InGameUI HUD + icon overlays onto the live UIRenderer.
    ///
    /// Called from the presentation-shell / host present path so
    /// `flush_ui_to_frame` submits them after the 3D scene (C++ postDraw).
    pub fn draw_live_ingame_hud(&mut self, frame: u32) -> LiveInGameHudDrawCounts {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            {
                let guard = ui;
                guard.expire_hud_messages(frame);
            }
        }
        let mut counts = LiveInGameHudDrawCounts::default();
        self.draw_ingame_post_draw_hud(frame, &mut counts);
        self.draw_drawable_icon_overlays(&mut counts);
        let _ = self.flush_text_bearing_drawables();
        self.last_live_ingame_hud_draw = counts;
        counts
    }

    fn packed_ingame_hud_snapshot(
        &mut self,
        frame: u32,
    ) -> (
        Vec<(String, [f32; 4])>,
        bool,
        Vec<(String, String, bool)>,
        Vec<(String, [f32; 3], (u8, u8, u8, u8), u32, u32)>,
        Vec<game_engine::common::world_animation::WorldAnimationPresentation>,
    ) {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return (Vec::new(), false, Vec::new(), Vec::new(), Vec::new());
        };
        let guard = ui;
        let messages: Vec<(String, [f32; 4])> = guard
            .hud_messages()
            .iter()
            .rev()
            .take(6)
            .map(|m| {
                let a = ((m.color >> 24) & 0xFF) as f32 / 255.0;
                let r = ((m.color >> 16) & 0xFF) as f32 / 255.0;
                let g = ((m.color >> 8) & 0xFF) as f32 / 255.0;
                let b = (m.color & 0xFF) as f32 / 255.0;
                (m.text.clone(), [r, g, b, a])
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        crate::gui::ingame_ui::step_live_hud(&mut guard.live_hud, frame);
        let subtitle = crate::gui::ingame_ui::military_subtitle_is_active(&guard.live_hud);
        guard.play_live_hud_typing_sounds();
        // C++ draws named timers (0.05,0.7) and superweapon timers (0.7,0.7)
        // independently. Named lines must not replace the SW strip.
        let timers: Vec<(String, String, bool)> = guard
            .presentation_superweapon_timers()
            .iter()
            .map(|t| (t.name.clone(), t.countdown_text.clone(), t.ready))
            .collect();
        let floating = guard.presentation_floating_texts().to_vec();
        let world_anims = guard.presentation_world_anims().to_vec();
        (messages, subtitle, timers, floating, world_anims)
    }

    fn draw_ingame_post_draw_hud(&mut self, frame: u32, counts: &mut LiveInGameHudDrawCounts) {
        use crate::display::view::{Point3, with_tactical_view_ref};
        use glam::Vec2;

        let (messages, subtitle, timers, floating, world_anims) =
            self.packed_ingame_hud_snapshot(frame);
        counts.messages = messages.len() as u32;
        counts.military_subtitles = u32::from(subtitle);
        counts.superweapon_timers = timers.len() as u32;
        counts.floating_texts = floating.len() as u32;

        let floating_clear: Vec<_> = floating
            .iter()
            .map(|(_, pos, _, _, _)| {
                self.get_shroud_status_for_player(
                    self.local_player_id(),
                    &crate::system::Coord3D::new(pos[0], pos[1], pos[2]),
                ) == ShroudStatus::Clear
            })
            .collect();
        let animation_logic_frame = self.owned_world_animations.logic_frame;
        let prepared_animations: Vec<_> = world_anims
            .iter()
            .map(|animation| {
                let pos = self
                    .owned_world_animations
                    .prepare_draw(animation, animation_logic_frame)?;
                (self.get_shroud_status_for_player(
                    self.local_player_id(),
                    &crate::system::Coord3D::new(pos[0], pos[1], pos[2]),
                ) == ShroudStatus::Clear)
                    .then_some(pos)
            })
            .collect();
        let (named, timer_styles, countdown_style) =
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                let named = crate::gui::ingame_ui::live_named_timer_draw(&mut ui.live_hud, frame);
                ui.play_live_hud_typing_sounds();
                let styles: Vec<_> = timers
                    .iter()
                    .map(|(_, _, ready)| {
                        crate::gui::ingame_ui::live_superweapon_draw_style(
                            &mut ui.live_hud,
                            frame,
                            *ready,
                        )
                    })
                    .collect();
                let countdown = crate::gui::ingame_ui::live_hud_countdown_style(&ui.live_hud);
                (named, styles, countdown)
            } else {
                (
                    Vec::new(),
                    Vec::new(),
                    crate::gui::ingame_ui::LiveCountdownStyle::default(),
                )
            };
        if let Some(renderer) = self.ui_renderer.as_mut() {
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

            renderer.paint_screen_hud(|renderer| {
                // C++ InGameUI::postDraw messages (InGameUI.cpp:3429-3458).
                let mut y = 10.0;
                for (text, color) in &messages {
                    // C++ dropColor=black with fill alpha; W3DDisplayString::draw uses +1,+1.
                    let drop = [0.0, 0.0, 0.0, color[3]];
                    let _ = renderer.draw_text_simple(text, Vec2::new(11.0, y + 1.0), 10.0, drop);
                    let _ = renderer.draw_text_simple(text, Vec2::new(10.0, y), 10.0, *color);
                    y += 14.0;
                }

                // C++ military subtitle (InGameUI.cpp:3461-3484).
                if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                    crate::gui::ingame_ui::paint_live_military_subtitle(
                        &mut ui.live_hud,
                        renderer,
                        (screen_w, screen_h),
                    );
                }

                // Named timers (C++ InGameUI.cpp:3699-3784) at admitted InGameUI.ini pos/sizes.
                let mut nt_y = countdown_style.named_timer_position.1 * screen_h;
                let nt_x = countdown_style.named_timer_position.0 * screen_w;
                for (text, color, ready) in &named {
                    let a = ((color >> 24) & 0xFF) as f32 / 255.0;
                    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
                    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
                    let b = (color & 0xFF) as f32 / 255.0;
                    let size = if *ready {
                        countdown_style.named_timer_ready_point_size
                    } else {
                        countdown_style.named_timer_normal_point_size
                    };
                    let _ = renderer.draw_text_simple(text, Vec2::new(nt_x, nt_y), size, [r, g, b, a]);
                    nt_y -= 12.0;
                }

                // C++ superweapon timers (InGameUI.cpp:3487-3678) at admitted InGameUI.ini pos/sizes.
                // READY blinks flash color vs default (color 0) and uses ready font size.
                let mut sw_y = countdown_style.superweapon_position.1 * screen_h;
                let sw_x = countdown_style.superweapon_position.0 * screen_w;
                for ((name, countdown, _), (color, size)) in timers.iter().zip(timer_styles) {
                    let line = format!("{name} {countdown}");
                    let _ = renderer.draw_text_simple(&line, Vec2::new(sw_x, sw_y), size, color);
                    sw_y += 16.0;
                }
            });

            // C++ InGameUI::drawFloatingText (InGameUI.cpp:5082-5115).
            for ((text, pos, color, spawn_frame, timeout), clear) in
                floating.iter().zip(&floating_clear)
            {
                let timeout_frames = (*timeout).max(1);
                let frame_timeout = spawn_frame.saturating_add(timeout_frames);
                let spawn_alpha = color.3;
                let alpha_u8 = crate::gui::ingame_ui::InGameUI::floating_text_alpha_at_frame(
                    spawn_alpha,
                    self.frame,
                    frame_timeout,
                    0.1,
                );
                if alpha_u8 == 0 {
                    continue;
                }
                let coord = crate::system::Coord3D::new(pos[0], pos[1], pos[2]);
                if !clear {
                    continue;
                }
                let lift = crate::gui::ingame_ui::InGameUI::floating_text_screen_offset_y(
                    self.frame.saturating_sub(*spawn_frame),
                    1.0,
                );
                let world = Point3::new(pos[0], pos[1], pos[2]);
                let Some(screen) = with_tactical_view_ref(|view| {
                    view.world_to_screen(&world)
                        .map(|pt| (pt.x as f32, pt.y as f32 - lift))
                }) else {
                    continue;
                };
                let rgba = crate::gui::ingame_ui::InGameUI::floating_text_draw_rgba(
                    (color.0, color.1, color.2),
                    alpha_u8,
                );
                let drop = [0.0, 0.0, 0.0, rgba[3]];
                let char_w = 8.0 * 0.6;
                let text_w = text.len() as f32 * char_w;
                let x = screen.0 - text_w * 0.5;
                let _ =
                    renderer.draw_text_simple(text, Vec2::new(x + 1.0, screen.1 + 1.0), 8.0, drop);
                let _ = renderer.draw_text_simple(text, Vec2::new(x, screen.1), 8.0, rgba);
            }

            // C++ InGameUI::updateAndDrawWorldAnimations (InGameUI.cpp:5323-5418).
            for (animation, prepared) in world_anims.iter().zip(&prepared_animations) {
                let Some(pos) = *prepared else {
                    continue;
                };
                let world = Point3::new(pos[0], pos[1], pos[2]);
                let alpha = self
                    .owned_world_animations
                    .visible_alpha(animation, animation_logic_frame);
                let Some(screen) = with_tactical_view_ref(|view| view.world_to_screen(&world))
                else {
                    continue;
                };
                let zoom_scale = with_tactical_view_ref(|view| {
                    let zoom = view.zoom();
                    if zoom > 0.0 {
                        view.max_zoom() / zoom
                    } else {
                        1.0
                    }
                });
                self.owned_world_animations.draw(
                    animation,
                    screen.x as f32,
                    screen.y as f32,
                    zoom_scale,
                    alpha,
                    animation_logic_frame,
                    renderer,
                );
            }

            // C++ W3DMouse.cpp:565-567 / Mouse.cpp:963-1023 — tooltip after delay.
            if let Some(mouse) = self.subsystem_manager.input_mouse.as_mut() {
                let mouse = mouse;
                crate::gui::ui_globals::tick_cursor_tooltip_from_mouse(mouse);
                let _ = crate::gui::ui_globals::submit_cursor_tooltip_from_mouse(renderer, mouse);
            }
        };
    }

    fn draw_drawable_icon_overlays(&mut self, counts: &mut LiveInGameHudDrawCounts) {
        use crate::drawable::drawable::health_bar_colors;
        use crate::gui::ui_renderer::UIRect;
        use glam::Vec2;

        if self.drawable_icon_camera.as_ref().is_some_and(|camera| camera.fx_pitch < 0.0) {
            return;
        }

        let overlays: Vec<_> = self
            .drawables
            .drawable_map
            .iter()
            .filter(|(_, drawable)| drawable.is_visible())
            .filter_map(|(&id, drawable)| {
                drawable
                    .downcast_ref::<crate::drawable::drawable::BasicDrawable>()
                    .filter(|basic| !basic.icon_ui_hidden_by_shroud())
                    .map(|basic| (id, basic.overlay_data.clone()))
            })
            .filter(|(_, overlay)| {
                overlay.visible
                    && (overlay.health_region.is_some()
                        || overlay.construct_center.is_some()
                        || overlay.caption.as_ref().is_some_and(|c| !c.is_empty()))
            })
            .collect();
        counts.icon_overlays = overlays.len() as u32;

        let display_facts = self.script_display.fx().draw_facts();
        if let Some(renderer) = self.ui_renderer.as_mut() {
            for (_, overlay) in &overlays {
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
                        let _ = self.window_manager_owner.with_manager(|manager| {
                            let mut draw_context =
                                crate::gui::window_draw_context::WindowDrawContext {
                                    shell_scheme: None,
                                    renderer: Some(&mut *renderer),
                                    display: display_facts.clone(),
                                    ime: Some(&self.ime),
                                    manager: Some(manager),
                                    receiving_power: None,
                                    receiving_images: None,
                                    ..Default::default()
                                };
                            if let Some(image) = manager.win_find_image(name) {
                                let w = image.width.max(1);
                                let h = image.height.max(1);
                                let x1 = (bar_x + bar_w).round() as i32 + 1;
                                let y1 = bar_y.round() as i32 + 1;
                                manager.win_draw_image(
                                    &image,
                                    x1,
                                    y1,
                                    x1 + w,
                                    y1 + h,
                                    crate::gui::WIN_COLOR_UNDEFINED,
                                    &mut draw_context,
                                );
                            }
                        });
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
                        let drew = self.window_manager_owner.with_manager(|manager| {
                            let mut draw_context =
                                crate::gui::window_draw_context::WindowDrawContext {
                                    shell_scheme: None,
                                    renderer: Some(&mut *renderer),
                                    display: display_facts.clone(),
                                    ime: Some(&self.ime),
                                    manager: Some(manager),
                                    receiving_power: None,
                                    receiving_images: None,
                                    ..Default::default()
                                };
                            if let Some(image) = manager.win_find_image(name) {
                                manager.win_draw_image(
                                    &image,
                                    x as i32,
                                    pip_y as i32,
                                    (x + pip) as i32,
                                    (pip_y + pip) as i32,
                                    crate::gui::WIN_COLOR_UNDEFINED,
                                    &mut draw_context,
                                );
                                true
                            } else {
                                false
                            }
                        });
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
                            crate::gui::WIN_COLOR_UNDEFINED
                        } else if infantry {
                            0xFF00_FF00 // C++ INFANTRY_COLOR GameMakeColor(0,255,0,255)
                        } else {
                            0xFF00_00FF // C++ NON_INFANTRY_COLOR GameMakeColor(0,0,255,255)
                        };
                        let drew = self.window_manager_owner.with_manager(|manager| {
                            let mut draw_context =
                                crate::gui::window_draw_context::WindowDrawContext {
                                    shell_scheme: None,
                                    renderer: Some(&mut *renderer),
                                    display: display_facts.clone(),
                                    ime: Some(&self.ime),
                                    manager: Some(manager),
                                    receiving_power: None,
                                    receiving_images: None,
                                    ..Default::default()
                                };
                            if let Some(image) = manager.win_find_image(name) {
                                manager.win_draw_image(
                                    &image,
                                    x as i32,
                                    pip_y as i32,
                                    (x + pip) as i32,
                                    (pip_y + pip) as i32,
                                    tint,
                                    &mut draw_context,
                                );
                                true
                            } else {
                                false
                            }
                        });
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

                // Anim2D overlays are submitted after this lock (Anim2D::draw
                // acquires the UI renderer itself).

                if let Some(numeral) = overlay.group_numeral.as_deref() {
                    let _ = renderer.draw_text_simple(
                        numeral,
                        Vec2::new(bar_x + 1.0, bar_y + bar_h + 2.0),
                        12.0,
                        [0.0, 0.0, 0.0, 1.0],
                    );
                    let _ = renderer.draw_text_simple(
                        numeral,
                        Vec2::new(bar_x, bar_y + bar_h + 1.0),
                        12.0,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }
                if let Some(letter) = overlay.formation_letter.as_deref() {
                    let _ = renderer.draw_text_simple(
                        letter,
                        Vec2::new(bar_x + 12.0, bar_y + bar_h + 1.0),
                        12.0,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }

                draw_cpp_drawable_caption(renderer, overlay);
            }
        };

        if let Some(renderer) = self.ui_renderer.as_mut() {
            let drawables = &mut self.drawables.state;
            let content = self.owned_world_animations.disabled_icon_content(self.input_authority);
            for (id, overlay) in &overlays {
                let disabled = if overlay.show_disabled && overlay.health_region.is_some() {
                    drawables
                        .drawable_map
                        .get_mut(id)
                        .and_then(|drawable| drawable.downcast_mut::<BasicDrawable>())
                        .and_then(|drawable| {
                            drawable.disabled_icon_for_draw(
                                &drawables.anim2d,
                                content,
                                &mut self.client_random,
                            )
                        })
                } else {
                    None
                };
                let disabled = match (disabled, content) {
                    (Some(icon), DisabledIconContent::Receiving(Some(template))) => {
                        self.receiving_ui_images.as_mut().map(|images| {
                            (icon, Some((template.as_ref(), images)))
                        })
                    }
                    (Some(icon), DisabledIconContent::Compatibility) => Some((icon, None)),
                    _ => None,
                };
                draw_overlay_anim2d_icons(renderer, overlay, disabled, &mut self.client_random);
            }
        }
    }

    fn icon_overlay_object_ids(&self) -> std::collections::HashSet<u32> {
        self.drawables
            .drawable_map
            .values()
            .filter_map(|drawable| {
                let basic = drawable.downcast_ref::<crate::drawable::drawable::BasicDrawable>()?;
                if basic.overlay_data.visible && basic.overlay_data.health_region.is_some() {
                    drawable.get_object_id()
                } else {
                    None
                }
            })
            .collect()
    }

    /// Wave 978: host presentation selection health bars (InGameUI residual).
    ///
    /// Full InGameUI::draw is not on the presentation shell path; stamp residual
    /// selection HUD here so empty dual-world still shows selection health.
    fn draw_presentation_selection_residual(&mut self) {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        let guard = ui;
        let units: Vec<_> = guard.presentation_selection_residual().to_vec();
        let _ = guard;
        if units.is_empty() {
            return;
        }

        use crate::display::view::{Point3, with_tactical_view_ref};
        use crate::gui::ui_renderer::UIRect;

        let overlay_ids = self.icon_overlay_object_ids();
        if let Some(renderer) = self.ui_renderer.as_mut() {
            for u in &units {
                if overlay_ids.contains(&u.object_id) {
                    continue;
                }
                let world_pt = Point3::new(u.position[0], u.position[1], u.position[2]);
                let Some(screen) = with_tactical_view_ref(|view| {
                    view.world_to_screen(&world_pt)
                        .map(|pt| (pt.x as f32, pt.y as f32))
                }) else {
                    continue;
                };
                let health_pct = u.health_pct.clamp(0.0, 1.0);
                if health_pct <= 0.0 {
                    continue;
                }
                let bar_width = 40.0;
                let bar_height = 4.0;
                let bar_x = screen.0 - bar_width / 2.0;
                let bar_y = screen.1 - 30.0;
                let _ = renderer.draw_rect_with_scissor(
                    UIRect::new(bar_x, bar_y, bar_width, bar_height),
                    [0.2, 0.2, 0.2, 0.7],
                    None,
                );
                let fill_color = if health_pct > 0.66 {
                    [0.0, 1.0, 0.0, 0.9]
                } else if health_pct > 0.33 {
                    [1.0, 1.0, 0.0, 0.9]
                } else {
                    [1.0, 0.0, 0.0, 0.9]
                };
                let _ = renderer.draw_rect_with_scissor(
                    UIRect::new(bar_x, bar_y, bar_width * health_pct, bar_height),
                    fill_color,
                    None,
                );
            }
        };
    }
}

fn draw_cpp_construct_percent(
    renderer: &mut crate::gui::ui_renderer::UIRenderer,
    overlay: &crate::drawable::drawable::DrawableOverlayData,
) {
    use crate::gui::ui_renderer::{TextAlignment, TextLayout, UIRect, VerticalAlignment};

    let Some((center, text)) = overlay.construct_center.zip(overlay.construct_text.as_deref()) else {
        return;
    };
    let font_size = crate::gui::font::font_pixel_size(10) as f32;
    let width = renderer.screen_size().0 as f32;
    let x = center.x as f32 - width * 0.5;
    let y = center.y as f32;
    let mut layout = TextLayout {
        text: text.to_owned(),
        font_size,
        color: [0.0, 0.0, 0.0, 1.0],
        bounds: UIRect::new(x + 1.0, y + 1.0, width, (font_size * 1.2).ceil()),
        alignment: TextAlignment::Center,
        vertical_alignment: VerticalAlignment::Top,
        word_wrap: false,
        single_line: true,
    };
    let _ = renderer.draw_text(&layout, 0.0);
    layout.bounds.x = x;
    layout.bounds.y = y;
    layout.color = [1.0, 1.0, 1.0, 1.0];
    let _ = renderer.draw_text(&layout, 0.0);
}

/// C++ `Anim2D::draw` for drawable HUD icons (`Drawable.cpp` heal/bomb/disabled/enthusiastic/emoticon).
fn draw_overlay_anim2d_icons(
    renderer: &mut crate::gui::ui_renderer::UIRenderer,
    overlay: &crate::drawable::drawable::DrawableOverlayData,
    disabled: Option<(
        &crate::drawable::drawable::Anim2DIcon,
        Option<(
            &parking_lot::RwLock<game_engine::common::ini::ini_animation::Anim2DTemplate>,
            &mut crate::display::image::ImageCollection,
        )>,
    )>,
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

    if overlay.show_healing {
        let (name, scale) = match overlay.healing_icon_type {
            1 => ("StructureHeal", 0.33),
            2 => ("VehicleHeal", 0.7),
            _ => ("DefaultHeal", 0.7),
        };
        let size = bar_w * scale;
        let x = lo.x as f32 + bar_w * 0.75 - size * 0.5;
        let y = lo.y as f32 - size;
        try_icon(renderer, name, x, y, size, [0.35, 1.0, 0.45, 0.95]);
    }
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
    if let Some((icon, receiving)) = disabled {
        icon.draw_above_health_bar(lo.x, lo.y, receiving, renderer);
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

/// C++ `Anim2D::draw` for InGameUI world animations (`MoneyPickUp` SCPDollar loop).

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

#[cfg(test)]
mod owned_display_decal_tests {
    use super::*;
    use crate::display::display::collect_decal_items;
    use crate::effects::decals::{DecalManager, DecalSettings};
    use std::sync::{Arc, Mutex};

    #[test]
    fn draw_logic_frame_snapshot_follows_the_bound_visual_world() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(38, std::sync::atomic::Ordering::Relaxed);
        foreign
            .session_flags()
            .in_update_frame_plus_one
            .store(99, std::sync::atomic::Ordering::Relaxed);

        let mut client = GameClient::new().unwrap();
        client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(
            std::sync::Arc::clone(&owner),
        ));
        assert_eq!(client.draw_logic_frame_snapshot(), 37);

        client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(
            std::sync::Arc::clone(&foreign),
        ));
        assert_eq!(client.draw_logic_frame_snapshot(), 98);
    }

    #[test]
    fn decal_collection_uses_receiving_client_not_peer() {
        crate::test_support::ensure_ambient_host();
        if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
            module_path!(),
            "decal_collection_uses_receiving_client_not_peer",
        ) {
            return;
        }
        let mut owner = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        let mut owner_decals = DecalManager::new();
        owner_decals.create_decal(DecalSettings::scorch_mark(glam::Vec3::new(11.0, 0.0, 0.0), 1.0));
        owner.fx_mut().register_decal_manager(Arc::new(Mutex::new(owner_decals)));
        let mut peer_decals = DecalManager::new();
        peer_decals.create_decal(DecalSettings::scorch_mark(glam::Vec3::new(22.0, 0.0, 0.0), 1.0));
        peer.fx_mut().register_decal_manager(Arc::new(Mutex::new(peer_decals)));
        let projected = crate::radius_decal::enqueue_delivery_decal_argb_with_owner(
            &mut owner.drawables.projected_decals.manager,
            "SCCScudStorm_GLA", 200.0, 33.0, 0.0, 0.0, 0x21ff43, 0.25,
        ).expect("projected decal");
        let peer_projected = crate::radius_decal::enqueue_delivery_decal_argb_with_owner(
            &mut peer.drawables.projected_decals.manager,
            "SCCScudStorm_GLA", 200.0, 44.0, 0.0, 0.0, 0x21ff43, 0.25,
        ).expect("peer projected decal");

        let collect_owner = || collect_decal_items(
            owner.fx(), &owner.drawables.projected_decals.manager,
        );
        let items = collect_owner();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].position.x, 11.0);
        assert_eq!(items[1].position.x, 33.0);
        let items = collect_owner();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].position.x, 11.0);
        assert_eq!(items[1].position.x, 33.0);

        let empty = crate::fx_list::FxClientState::default();
        let items = collect_decal_items(&empty, &owner.drawables.projected_decals.manager);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].position.x, 33.0);
        projected.release();
        peer_projected.release();
    }
}

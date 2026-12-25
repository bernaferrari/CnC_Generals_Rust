//! Integration helpers for wiring ww3d-particles into the active renderer.
//!
//! These helpers centralize how particle systems obtain GPU resources so that
//! emitters and buffers no longer need to manage their own device/queue handles.

use crate::Renderer;
use crate::core::error::RendererResult;
use crate::pointgr::PointGroupMode;
use std::sync::Arc;
use ww3d_core::ww3d::Ww3dContext;
use ww3d_particles::buffer::{ParticleBuffer, RenderMode};
use ww3d_particles::emitter::ParticleEmitter;
use ww3d_particles::line_renderer::LineGroupRenderer;
use ww3d_particles::manager::ParticleSystemManager;
use ww3d_particles::point_group::{PointGroup, PointMode as ParticlePointMode};
use ww3d_particles::streak::SegmentedLineRenderer;


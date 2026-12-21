//! The render side consumes immutable rows while the driving thread runs client
//! callbacks. No game, drawable, asset manager or mutable frame crosses threads.
use super::{FrameObjects, PresentationFrame, UnitRenderInput};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};

type Rows = Vec<(usize, UnitRenderInput)>;

#[derive(Debug)]
pub(super) struct Pending {
    owner: Weak<PresentationFrame>,
    result: Receiver<Rows>,
}

struct Job {
    objects: FrameObjects,
    snow: bool,
    night: bool,
    tick: u32,
    reply: SyncSender<Rows>,
}

#[derive(Default)]
pub(crate) struct UnitPreparation {
    sender: Option<SyncSender<Job>>,
    thread: Option<JoinHandle<()>>,
}

fn can_prepare(o: &super::RenderableObject) -> bool {
    !o.destroyed && !o.engine_bridged && !o.drawable_hidden && o.receiving_draw_models.is_some()
}

impl UnitPreparation {
    pub(crate) fn schedule(&mut self, frame: &Rc<PresentationFrame>) {
        // Small scenes are cheaper inline. The fallback selector requires the
        // owning asset manager, so only dispatch rows with a frozen selector.
        const MIN_ROWS: usize = 128;
        if frame.objects.len() < MIN_ROWS || frame.render_memo.pending.borrow().is_some() {
            return;
        }
        if frame
            .objects
            .iter()
            .filter(|o| can_prepare(o))
            .nth(MIN_ROWS - 1)
            .is_none()
        {
            return;
        }
        if self.sender.is_none() {
            let (sender, receiver) = sync_channel::<Job>(1);
            let Ok(worker) = thread::Builder::new()
                .name("Unit draw preparation".into())
                .spawn(move || {
                    while let Ok(job) = receiver.recv() {
                        let rows = job
                            .objects
                            .iter()
                            .enumerate()
                            .filter(|(_, o)| can_prepare(o))
                            .map(|(index, object)| {
                                (
                                    index,
                                    UnitRenderInput::from_renderable_with_environment(
                                        None, object, job.snow, job.night, job.tick,
                                    ),
                                )
                            })
                            .collect();
                        // A discarded frame never holds up the next one.
                        let _ = job.reply.send(rows);
                    }
                })
            else {
                return;
            };
            self.thread = Some(worker);
            self.sender = Some(sender);
        }
        let (reply, result) = sync_channel(1);
        let job = Job {
            objects: frame.objects.clone(),
            snow: frame.world_env.is_snow,
            night: frame.world_env.night_model_condition,
            tick: frame.frame.0,
            reply,
        };
        if self.sender.as_ref().unwrap().try_send(job).is_ok() {
            frame.render_memo.pending.replace(Some(Pending {
                owner: Rc::downgrade(frame),
                result,
            }));
        }
    }
}

impl Drop for UnitPreparation {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

impl PresentationFrame {
    pub(super) fn take_prepared(&self) -> Rows {
        if !self.render_memo.is_armed() {
            return Vec::new();
        }
        self.render_memo
            .pending
            .take()
            .filter(|p| std::ptr::eq(p.owner.as_ptr(), self) && p.owner.strong_count() != 0)
            .and_then(|p| p.result.recv().ok())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    fn crowd() -> Rc<PresentationFrame> {
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("WorkerTank");
        template.add_kind_of(KindOf::Vehicle);
        template.set_authored_draw_models(Some("test_model"), &[]);
        logic.templates.insert(template.name.clone(), template);
        logic
            .create_object("WorkerTank", Team::USA, Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let seed = frame.objects[0].clone();
        frame.objects = (1..=140)
            .map(|i| {
                let mut row = seed.clone();
                row.position.x = i as f32;
                row.id.0 = i;
                row.drawable_hidden = i == 8;
                row.engine_bridged = i == 99;
                if i == 3 {
                    row.receiving_draw_models = None;
                }
                row
            })
            .collect();
        Rc::new(frame)
    }

    #[test]
    fn prepared_crowd_matches_inline_including_fallback_and_skipped_rows() {
        let frame = crowd();
        let expected = frame.unit_render_inputs();
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        assert!(frame.render_memo.pending.borrow().is_some());
        frame.arm_render_memo();
        assert_eq!(frame.take_unit_render_inputs(), expected);
        assert!(frame.render_memo.pending.borrow().is_none());
        frame.disarm_render_memo();
    }

    #[test]
    fn published_rows_share_storage_until_edited_and_encode_as_a_list() {
        let frame = crowd();
        let mut copy = frame.objects.clone();
        assert_eq!(frame.objects.as_ptr(), copy.as_ptr());
        copy[0].position.x = 808.;
        assert_ne!(frame.objects[0].position.x, 808.);
        let encoded = serde_json::to_vec(&copy).unwrap();
        assert_eq!(encoded, serde_json::to_vec(copy.as_slice()).unwrap());
        let decoded: FrameObjects = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded.len(), copy.len());
        assert_eq!(decoded[0].position.x, 808.);
    }

    #[test]
    fn replaced_or_cancelled_frame_cannot_supply_old_rows() {
        let mut frame = crowd();
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        Rc::make_mut(&mut frame).objects[0].position.x = 1234.0;
        frame.arm_render_memo();
        assert!(frame.take_prepared().is_empty());
        frame.disarm_render_memo();
        worker.schedule(&frame);
        frame.disarm_render_memo();
        assert!(frame.render_memo.pending.borrow().is_none());
    }
}

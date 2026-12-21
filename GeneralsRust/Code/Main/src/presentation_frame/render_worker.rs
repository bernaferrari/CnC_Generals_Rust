//! A bounded handoff of immutable snapshots. No borrowed world, UI, renderer,
//! or mutable GPU state crosses threads. The worker and inline fallback use
//! the same projection, including resident-only draws and disguise selection.
use super::{PresentationFrame, UnitRenderInput};
use std::sync::{
    Arc, Weak, OnceLock,
    mpsc::{SyncSender, sync_channel},
};
use std::thread::{self, JoinHandle};

type Rows = Vec<UnitRenderInput>;

#[derive(Debug)]
pub(super) struct Pending {
    owner: Weak<PresentationFrame>,
    result: Arc<OnceLock<Rows>>,
}

struct Job {
    frame: Weak<PresentationFrame>,
    reply: Weak<OnceLock<Rows>>,
}

#[derive(Default)]
pub(crate) struct UnitPreparation {
    sender: Option<SyncSender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl UnitPreparation {
    pub(crate) fn schedule(&mut self, frame: &Arc<PresentationFrame>) {
        // Small scenes stay inline. At most one queued frame, and an expired
        // frame can be dropped before doing any work.
        if frame.objects.len() < 128 || frame.render_memo.pending.lock().is_some() {
            return;
        }
        if self.sender.is_none() {
            let (sender, receiver) = sync_channel::<Job>(1);
            let Ok(worker) = thread::Builder::new()
                .name("Scene preparation".into())
                .spawn(move || {
                    while let Ok(job) = receiver.recv() {
                        // Only upgrade the reply for publication. A late draw, a
                        // cancelled pass or a replacement frame retires the ticket.
                        if job.reply.strong_count() == 0 {
                            continue;
                        }
                        if let Some(frame) = job.frame.upgrade() {
                            let rows = frame.project_unit_rows(|| job.reply.strong_count() == 0);
                            drop(frame);
                            if let (Some(rows), Some(reply)) = (rows, job.reply.upgrade()) {
                                let _ = reply.set(rows);
                            }
                        }
                    }
                })
            else {
                return;
            };
            self.thread = Some(worker);
            self.sender = Some(sender);
        }
        let result = Arc::new(OnceLock::new());
        let owner = Arc::downgrade(frame);
        let job = Job {
            frame: owner.clone(),
            reply: Arc::downgrade(&result),
        };
        if self.sender.as_ref().unwrap().try_send(job).is_ok() {
            *frame.render_memo.pending.lock() = Some(Pending { owner, result });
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
    pub(super) fn take_prepared(&self) -> Option<Rows> {
        if !self.render_memo.is_armed() {
            return None;
        }
        // A copy-on-write edit can move the value to a different allocation.
        // Never hold a memo lock across the handoff.
        let pending = self.render_memo.pending.lock().take()?;
        if !std::ptr::eq(pending.owner.as_ptr(), self) {
            return None;
        }
        // Never wait on the prep thread. Taking an unfinished ticket cancels
        // that projection and the caller computes this same snapshot inline.
        Arc::try_unwrap(pending.result).ok()?.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::FrameObjects;
    use glam::Vec3;

    fn crowd() -> Arc<PresentationFrame> {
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
        Arc::new(frame)
    }

    #[test]
    fn prepared_crowd_matches_inline_including_fallback_and_skipped_rows() {
        let frame = crowd();
        let expected = frame.unit_render_inputs();
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        assert!(frame.render_memo.pending.lock().is_some());
        frame.arm_render_memo();
        drop(worker); // Drain the queue deterministically for the ready path.
        assert_eq!(frame.take_prepared().expect("worker result"), expected);
        assert!(frame.render_memo.pending.lock().is_none());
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
    fn frame_lookup_tracks_reorder_duplicates_and_detached_edits() {
        let mut rows = crowd().objects.clone();
        let id = rows[0].id;
        let missing = crate::game_logic::ObjectId(u32::MAX);
        assert!(rows.by_id(missing).is_none());
        let original = rows.clone();
        rows[90].id = id;
        assert_eq!(rows.by_id(id).unwrap().position.x, 1.);
        assert_eq!(rows.last_by_id(id).unwrap().position.x, 91.);
        assert_eq!(rows.matching(id, |o| o.position.x > 10.).unwrap().position.x, 91.);
        rows.reverse();
        assert_eq!(rows.by_id(id).unwrap().position.x, 91.);
        rows.retain(|row| row.id != id);
        assert!(rows.by_id(id).is_none());
        assert_eq!(original.last_by_id(id).unwrap().position.x, 1.);
    }

    #[test]
    #[ignore = "manual timing of a full selection, including cold index construction"]
    fn measure_full_roster_selection() {
        use std::hint::black_box;
        use std::time::Instant;
        let mut frame = Arc::unwrap_or_clone(crowd());
        let seed = frame.objects[0].clone();
        frame.objects = (1..=1024).map(|i| {
            let mut row = seed.clone();
            row.id.0 = i;
            row.command_set_name = format!("CommandSet{}", i % 4);
            row
        }).collect();
        frame.selected = frame.objects.iter().rev().map(|row| row.id).collect();
        let linear = |frame: &PresentationFrame| {
            let mut names = Vec::new();
            for id in frame.selected.clone() {
                if let Some(o) = frame.objects.iter().find(|o| {
                    o.id == id && !o.destroyed && !o.sold && !o.unselectable && !o.masked
                }) {
                    names.push(o.command_set_name.clone());
                }
            }
            names
        };
        assert_eq!(linear(&frame), frame.selected_command_set_names());
        let mut samples = [Vec::new(), Vec::new()];
        for round in 0..31 {
            for mode in [round % 2, 1 - round % 2] {
                // Republish exactly the same inputs with an empty index every time.
                frame.objects = frame.objects.to_vec().into();
                let start = Instant::now();
                let names = if mode == 0 {
                    linear(black_box(&frame))
                } else {
                    black_box(&frame).selected_command_set_names()
                };
                samples[mode].push(start.elapsed());
                assert_eq!(black_box(names).len(), 1024);
            }
        }
        for sample in &mut samples {
            sample.sort();
        }
        eprintln!("1024 selected, median linear {:?}, indexed {:?}", samples[0][15], samples[1][15]);
    }

    #[test]
    fn stalled_worker_never_blocks_draw_or_publishes_into_the_next_draw() {
        let frame = crowd();
        let expected = frame.build_unit_render_inputs();
        let ticket = Arc::new(OnceLock::new());
        let late = Arc::downgrade(&ticket);
        *frame.render_memo.pending.lock() = Some(Pending {
            owner: Arc::downgrade(&frame),
            result: ticket,
        });
        frame.arm_render_memo();
        assert_eq!(frame.take_unit_render_inputs(), expected);
        assert!(late.upgrade().is_none());
        frame.disarm_render_memo();
        assert!(frame.project_unit_rows(|| true).is_none());
    }

    #[test]
    fn replaced_or_cancelled_frame_cannot_supply_old_rows() {
        let mut frame = crowd();
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        Arc::make_mut(&mut frame).objects[0].position.x = 1234.0;
        frame.arm_render_memo();
        assert!(frame.take_prepared().is_none());
        frame.disarm_render_memo();
        worker.schedule(&frame);
        frame.disarm_render_memo();
        assert!(frame.render_memo.pending.lock().is_none());
    }
}

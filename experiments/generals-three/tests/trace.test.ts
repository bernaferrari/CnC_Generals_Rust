import { test } from 'node:test'
import assert from 'node:assert/strict'
import { parseTrace } from '../src/format/trace.ts'
import { sample, toScene } from '../src/playback/sample.ts'

const obj = { id: 1, template: 'Car', team: 'A', position: [1, 2, 3], orientation: Math.PI - 0.1 }
const second = { ...obj, position: [5, 4, 1], orientation: -Math.PI + 0.1 }
const source = {
  schema: 'generals.frame_trace.v2',
  scenario: 'generated',
  final_frame: 2,
  frames: [
    { frame: 1, objects: [obj] },
    { frame: 2, objects: [second] },
  ],
}

test('projects game height and horizontal axes', () => {
  assert.deepEqual(toScene([1, 2, 3]), [1, 3, -2])
})
test('samples exact ticks and crosses pi along the short arc', () => {
  const trace = parseTrace(source)
  assert.deepEqual(sample(trace, 1).objects, [obj])
  assert.deepEqual(sample(trace, 2).objects, [second])
  const pose = sample(trace, 1.5).objects[0]
  assert.deepEqual(pose.position, [3, 3, 2])
  assert.ok(Math.abs(Math.PI - pose.orientation) < 1e-6)
  assert.deepEqual(sample(trace, 1).objects, [obj])
})
test('does not blend across gaps, replacement or removal', () => {
  const trace = parseTrace(source)
  trace.frames[1].frame = 3
  assert.deepEqual(sample(trace, 2.5).objects, [obj])
  trace.frames[1].frame = 2
  trace.frames[1].objects[0].template = 'Truck'
  assert.deepEqual(sample(trace, 1.5).objects, [obj])
  trace.frames[1].objects = []
  assert.deepEqual(sample(trace, 1.5).objects, [obj])
  assert.deepEqual(sample(trace, 2).objects, [])
})
test('rejects ambiguous, truncated or malformed recordings', () => {
  for (const invalid of [
    { schema: 'v3' },
    { final_frame: 3 },
    { frames: [] },
    { frames: source.frames.toReversed() },
    { frames: [{ frame: 2, objects: [obj, obj] }] },
    { frames: [{ frame: 2, objects: [{ ...obj, orientation: NaN }] }] },
    { frames: [{ frame: 2, objects: [{ ...obj, position: [1, 2] }] }] },
  ])
    assert.throws(() => parseTrace({ ...source, ...invalid }))
})

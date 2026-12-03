import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

test('overlapping exports obey the latest host pause and resume only one loop', () => {
  let id = 0, draws = 0;
  const frames = new Map();
  const context = {
    requestAnimationFrame(callback) { frames.set(++id, callback); return id; },
    cancelAnimationFrame(handle) { frames.delete(handle); }
  };
  const path = new URL('../web/scene-clock.js', import.meta.url);
  const create = runInNewContext(readFileSync(path, 'utf8') + '\ncreateSceneClock', context);
  const clock = create(() => draws++, () => {});
  clock.start();
  clock.setPaused(true);
  assert.equal(frames.size, 0);
  const image = clock.hold(), video = clock.hold();
  clock.setPaused(false);
  clock.setPaused(true);
  image();
  image();
  assert.equal(frames.size, 1);
  const [[handle, tick]] = frames;
  frames.delete(handle);
  tick(42);
  assert.equal(draws, 1);
  assert.equal(frames.size, 1);
  video();
  assert.equal(frames.size, 0);
  clock.setPaused(false);
  clock.setPaused(false);
  assert.equal(frames.size, 1);
});

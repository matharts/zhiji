import assert from 'node:assert/strict';
import test from 'node:test';
import { setImmediate as settle } from 'node:timers/promises';
import { bindSceneLifecycle } from '../src/scripts/scene-lifecycle.ts';

class MotionPreference extends EventTarget {
    matches = false;

    setReduced(matches: boolean) {
        this.matches = matches;
        this.dispatchEvent(new Event('change'));
    }
}

test('a superseded mount releases the shared canvas before its replacement starts', async () => {
    const motion = new MotionPreference();
    const page = new EventTarget();
    const firstMount = Promise.withResolvers<() => Promise<void>>();
    const firstDisposal = Promise.withResolvers<void>();
    const signals: AbortSignal[] = [];
    let releasing = false;
    let ready = false;

    bindSceneLifecycle((signal) => {
        signals.push(signal);
        if (signals.length === 1) return firstMount.promise;
        ready = true;
        return Promise.resolve(() => { ready = false; });
    }, motion, page);

    motion.setReduced(true);
    motion.setReduced(false);
    assert.equal(signals.length, 1);
    assert.equal(signals[0].aborted, true);

    firstMount.resolve(async () => {
        releasing = true;
        await firstDisposal.promise;
        ready = false;
    });
    await settle();
    assert.equal(releasing, true);
    assert.equal(signals.length, 1);
    assert.equal(ready, false);

    firstDisposal.resolve();
    await settle();
    assert.equal(signals.length, 2);
    assert.equal(signals[1].aborted, false);
    assert.equal(ready, true);
});

test('a page restored from cache waits for the active scene to finish disposal', async () => {
    const motion = new MotionPreference();
    const page = new EventTarget();
    const firstDisposal = Promise.withResolvers<void>();
    let mounts = 0;
    let ready = false;

    bindSceneLifecycle(async () => {
        const scene = ++mounts;
        ready = true;
        return async () => {
            ready = false;
            if (scene === 1) await firstDisposal.promise;
        };
    }, motion, page);
    await settle();

    page.dispatchEvent(new Event('pagehide'));
    assert.equal(ready, false);
    motion.setReduced(true);
    motion.setReduced(false);
    page.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true }));
    await settle();
    assert.equal(mounts, 1);

    firstDisposal.resolve();
    await settle();
    assert.equal(mounts, 2);
    assert.equal(ready, true);
});

test('reduced motion keeps the static fallback available without remounting', async () => {
    const motion = new MotionPreference();
    const page = new EventTarget();
    let attempts = 0;
    motion.setReduced(true);

    bindSceneLifecycle(async () => {
        attempts += 1;
        return undefined;
    }, motion, page);
    assert.equal(attempts, 0);

    motion.setReduced(false);
    await settle();
    motion.setReduced(false);
    await settle();
    assert.equal(attempts, 1);
});

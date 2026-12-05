import assert from 'node:assert/strict';
import test from 'node:test';
import { createSceneCleanupScope } from '../src/scripts/scene-cleanup.ts';

test('scene cleanup releases every resource once in reverse registration order', async () => {
    const scope = createSceneCleanupScope();
    const released: string[] = [];
    scope.add(() => released.push('renderer'));
    scope.add(async () => {
        await Promise.resolve();
        released.push('timeline');
    });
    scope.add(() => released.push('listener'));

    await Promise.all([scope.dispose(), scope.dispose()]);

    assert.deepEqual(released, ['listener', 'timeline', 'renderer']);
    assert.equal(scope.disposed, true);
});

test('a failed compile setup still releases registered listeners and timelines', async () => {
    const scope = createSceneCleanupScope();
    const page = new EventTarget();
    const released: string[] = [];
    let events = 0;
    const onResize = () => { events += 1; };

    scope.listen(page, 'resize', onResize);
    scope.add(() => released.push('timeline'));
    try {
        await Promise.reject(new Error('injected compile failure'));
    } catch {
        await scope.dispose();
    }

    page.dispatchEvent(new Event('resize'));
    assert.equal(events, 0);
    assert.deepEqual(released, ['timeline']);
});

test('cleanup continues after an earlier release fails and a lost device is idempotent', async () => {
    const scope = createSceneCleanupScope();
    const lost = Promise.withResolvers<void>();
    const released: string[] = [];
    scope.add(() => released.push('renderer'));
    scope.add(() => {
        released.push('timeline');
        throw new Error('timeline release failed');
    });
    void lost.promise.then(() => scope.dispose()).catch(() => {});

    lost.resolve();
    await assert.rejects(scope.dispose(), /timeline release failed/u);
    await scope.dispose().catch(() => {});

    assert.deepEqual(released, ['timeline', 'renderer']);
});

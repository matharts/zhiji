export type SceneCleanup = () => unknown;

export interface SceneCleanupScope {
    readonly disposed: boolean;
    add(cleanup: SceneCleanup): void;
    listen<E extends Event = Event>(
        target: EventTarget,
        type: string,
        listener: (event: E) => void,
        options?: boolean | AddEventListenerOptions,
    ): void;
    dispose(): Promise<void>;
}

/** 按登记逆序释放场景资源；任一清理失败不会跳过后面的资源。 */
export function createSceneCleanupScope(): SceneCleanupScope {
    const cleanups: SceneCleanup[] = [];
    let disposal: Promise<void> | undefined;

    return {
        get disposed() {
            return Boolean(disposal);
        },
        add(cleanup) {
            if (disposal) throw new Error("Cannot register cleanup after disposal.");
            cleanups.push(cleanup);
        },
        listen<E extends Event = Event>(
            target: EventTarget,
            type: string,
            listener: (event: E) => void,
            options?: boolean | AddEventListenerOptions,
        ) {
            const eventListener = listener as EventListener;
            target.addEventListener(type, eventListener, options);
            this.add(() => target.removeEventListener(type, eventListener, options));
        },
        dispose() {
            if (disposal) return disposal;
            const pending = cleanups.splice(0).reverse();
            disposal = (async () => {
                let failure: unknown;
                for (const cleanup of pending) {
                    try {
                        await cleanup();
                    } catch (error) {
                        failure ??= error;
                    }
                }
                if (failure !== undefined) throw failure;
            })();
            return disposal;
        },
    };
}

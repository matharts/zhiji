type DisposeScene = () => void | Promise<void>;
type MountScene = (signal: AbortSignal) => Promise<DisposeScene | undefined>;

/** 根据页面和动效偏好启停场景，同一画布等待前一个实例完成释放后才重新使用。 */
export function bindSceneLifecycle(
    mount: MountScene,
    reducedMotion: Pick<MediaQueryList, "matches" | "addEventListener">,
    page: Pick<Window, "addEventListener"> = window,
) {
    let pageActive = true;
    let enabled = false;
    let transitioning = false;
    let mounting: AbortController | undefined;
    let dispose: DisposeScene | undefined;

    async function reconcile() {
        if (transitioning) return;
        transitioning = true;
        try {
            while (enabled !== Boolean(dispose)) {
                if (dispose) {
                    const release = dispose;
                    dispose = undefined;
                    await release();
                    continue;
                }

                const attempt = new AbortController();
                mounting = attempt;
                const release = await mount(attempt.signal);
                mounting = undefined;
                if (!attempt.signal.aborted) {
                    dispose = release;
                    return;
                }
                await release?.();
            }
        } finally {
            mounting = undefined;
            transitioning = false;
        }
    }

    function synchronize() {
        const next = pageActive && !reducedMotion.matches;
        if (next === enabled) return;
        enabled = next;
        if (!enabled) mounting?.abort();
        void reconcile().catch((error: unknown) => {
            console.warn("WebGPU background lifecycle failed.", error);
        });
    }

    reducedMotion.addEventListener("change", synchronize);
    page.addEventListener("pagehide", () => {
        pageActive = false;
        synchronize();
    });
    page.addEventListener("pageshow", (event) => {
        if (!event.persisted) return;
        pageActive = true;
        synchronize();
    });
    synchronize();
}

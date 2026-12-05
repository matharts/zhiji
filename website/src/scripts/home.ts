import { gsap } from "gsap";
import Lenis from "lenis";
import "lenis/dist/lenis.css";
import { bindSceneLifecycle } from "./scene-lifecycle.ts";
import { mountScene } from "./scene.ts";
import "./flight-demo.ts";

const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
const finePointer = window.matchMedia("(pointer: fine)");
// 功能尚未挂载时使用空回调，允许偏好变化和页面退出统一执行清理。
let cleanMotion = () => {};

/** 清理旧动画后按动效和指针偏好安装滚动效果，并保留可逆清理入口。 */
function setupMotion() {
    cleanMotion();
    cleanMotion = () => {};
    if (reduced.matches) return;
    const context = gsap.context(() => {
        gsap.from(".hero-copy > *", {
            y: 18,
            opacity: 0.65,
            duration: 0.85,
            stagger: 0.09,
            ease: "power3.out",
        });
    });
    const lenis = finePointer.matches
        ? new Lenis({ lerp: 0.12, anchors: true, autoRaf: false })
        : null;
    // GSAP 提供秒，Lenis 接收毫秒；两者共用同一帧调度。
    const tick = (time: number) => lenis?.raf(time * 1000);
    if (lenis) gsap.ticker.add(tick);
    cleanMotion = () => {
        context.revert();
        if (lenis) {
            gsap.ticker.remove(tick);
            lenis.destroy();
        }
    };
}

reduced.addEventListener("change", setupMotion);
finePointer.addEventListener("change", setupMotion);
window.addEventListener("pagehide", () => cleanMotion());
window.addEventListener("pageshow", (event) => {
    if (event.persisted) setupMotion();
});
setupMotion();
bindSceneLifecycle(mountScene, reduced);

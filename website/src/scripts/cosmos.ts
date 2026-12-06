const canvas = document.querySelector<HTMLCanvasElement>("[data-cosmos]");
const context = canvas?.getContext("2d");

/** 由整数坐标生成稳定归一化噪声种子，使重绘星空保持一致。 */
function hash(x: number, y: number): number {
    let value = Math.imul(x, 374761393) + Math.imul(y, 668265263);
    value = Math.imul(value ^ (value >>> 13), 1274126177);
    return ((value ^ (value >>> 16)) >>> 0) / 4294967295;
}

/** 将网格横向插值一次，供落在同一对网格行的像素共用。 */
function noiseLayer(width: number, height: number, frequency: number) {
    const rowCount = Math.floor((height - 1) * frequency) + 2;
    const lattice = new Float64Array(Math.floor((width - 1) * frequency) + 2);
    const columns = new Uint32Array(width);
    const blends = new Float64Array(width);
    const rows = new Float64Array(width * rowCount);
    for (let x = 0; x < width; x += 1) {
        const coordinate = x * frequency;
        const column = Math.floor(coordinate);
        const fraction = coordinate - column;
        columns[x] = column;
        blends[x] = fraction * fraction * (3 - 2 * fraction);
    }
    for (let row = 0; row < rowCount; row += 1) {
        for (let column = 0; column < lattice.length; column += 1) {
            lattice[column] = hash(column, row);
        }
        const offset = row * width;
        for (let x = 0; x < width; x += 1) {
            const column = columns[x];
            const blend = blends[x];
            rows[offset + x] = lattice[column] * (1 - blend) + lattice[column + 1] * blend;
        }
    }
    const offsets = new Uint32Array(height);
    const weights = new Float64Array(height);
    for (let y = 0; y < height; y += 1) {
        const coordinate = y * frequency;
        const row = Math.floor(coordinate);
        const fraction = coordinate - row;
        offsets[y] = row * width;
        weights[y] = fraction * fraction * (3 - 2 * fraction);
    }
    return { width, rows, offsets, weights };
}

/** 用同一平滑权重对预先生成的两行做纵向插值。 */
function noiseAt(layer: ReturnType<typeof noiseLayer>, x: number, y: number) {
    const offset = layer.offsets[y] + x;
    const weight = layer.weights[y];
    return layer.rows[offset] * (1 - weight) + layer.rows[offset + layer.width] * weight;
}

/** 按视口尺寸绘制静态星空，限制像素倍率以控制背景开销。 */
function drawSky() {
    if (!canvas || !context) return;
    const width = Math.max(1, window.innerWidth);
    const height = Math.max(1, window.innerHeight);
    const ratio = Math.min(window.devicePixelRatio || 1, 1.5);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, height);

    const haze = document.createElement("canvas");
    haze.width = Math.max(100, Math.ceil(width / 7));
    haze.height = Math.max(100, Math.ceil(height / 7));
    const hazeContext = haze.getContext("2d");
    if (hazeContext) {
        const image = hazeContext.createImageData(haze.width, haze.height);
        const broad = noiseLayer(haze.width, haze.height, 0.025);
        const medium = noiseLayer(haze.width, haze.height, 0.05);
        const fine = noiseLayer(haze.width, haze.height, 0.1);
        const ridges = Float64Array.from({ length: haze.width }, (_, x) => {
            const u = x / haze.width;
            return 0.63 - u * 0.28 + Math.sin(u * 6) * 0.06;
        });
        for (let y = 0; y < haze.height; y += 1) {
            const v = y / haze.height;
            for (let x = 0; x < haze.width; x += 1) {
                const band = Math.exp(-((v - ridges[x]) ** 2) / 0.055);
                const cloud =
                    noiseAt(broad, x, y) * 0.55 +
                    noiseAt(medium, x, y) * 0.27 +
                    noiseAt(fine, x, y) * 0.18;
                const alpha =
                    Math.pow(Math.max(0, (cloud - 0.28) * 1.6), 1.6) * band;
                const index = (y * haze.width + x) * 4;
                image.data[index] = 117;
                image.data[index + 1] = 80;
                image.data[index + 2] = 174;
                image.data[index + 3] = Math.min(60, Math.round(alpha * 58));
            }
        }
        hazeContext.putImageData(image, 0, 0);
        context.imageSmoothingEnabled = true;
        context.drawImage(haze, 0, 0, width, height);
    }

    const count = Math.min(
        380,
        Math.max(105, Math.round((width * height) / 3700)),
    );
    for (let i = 0; i < count; i += 1) {
        const x = hash(i + 17, 51) * width;
        const y = hash(i + 31, 83) * height;
        const brightness = hash(i + 79, 13);
        const radius =
            brightness > 0.96 ? 1.15 : brightness > 0.78 ? 0.7 : 0.42;
        const opacity = 0.16 + brightness * 0.48;
        context.beginPath();
        context.fillStyle = `rgba(237, 229, 255, ${opacity})`;
        context.arc(x, y, radius, 0, Math.PI * 2);
        context.fill();
        if (brightness > 0.985) {
            const glow = context.createRadialGradient(x, y, 0, x, y, 5);
            glow.addColorStop(0, "rgba(218, 198, 255, 0.25)");
            glow.addColorStop(1, "rgba(218, 198, 255, 0)");
            context.fillStyle = glow;
            context.fillRect(x - 5, y - 5, 10, 10);
        }
    }
}

if (canvas && context) {
    let resizeFrame = 0;
    // 合并同一帧内的尺寸变化，避免连续重绘背景。
    const resize = () => {
        cancelAnimationFrame(resizeFrame);
        resizeFrame = requestAnimationFrame(drawSky);
    };
    drawSky();
    window.addEventListener("resize", resize, { passive: true });
    window.addEventListener("pagehide", () => {
        cancelAnimationFrame(resizeFrame);
        window.removeEventListener("resize", resize);
    });
    window.addEventListener("pageshow", (event) => {
        if (!event.persisted) return;
        drawSky();
        window.addEventListener("resize", resize, { passive: true });
    });
}

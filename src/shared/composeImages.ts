/** One image as the backend hands it over and the chat sends it. */
export interface EncodedImage {
  mime: string;
  base64: string;
}

const MAX_WIDTH = 1280;
const MAX_HEIGHT = 4096;
const GAP = 12;

function load(img: EncodedImage): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const el = new Image();
    el.onload = () => resolve(el);
    el.onerror = () => reject(new Error("图片无法读取"));
    el.src = `data:${img.mime};base64,${img.base64}`;
  });
}

/**
 * Chat messages carry one image, so several attachments are stacked top to bottom into a single
 * JPEG (width capped at 1280px, height at 4096px) that the model reads in order.
 */
export async function composeImages(images: EncodedImage[]): Promise<EncodedImage> {
  if (images.length === 1) return images[0];
  const loaded = await Promise.all(images.map(load));
  const width = Math.min(MAX_WIDTH, Math.max(...loaded.map((i) => i.naturalWidth)));
  const parts = loaded.map((el) => {
    const s = Math.min(1, width / el.naturalWidth);
    return { el, w: Math.round(el.naturalWidth * s), h: Math.round(el.naturalHeight * s) };
  });
  const height = parts.reduce((sum, p) => sum + p.h, 0) + GAP * (parts.length - 1);
  const k = Math.min(1, MAX_HEIGHT / height);
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(width * k);
  canvas.height = Math.round(height * k);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("无法合成图片");
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  let y = 0;
  for (const p of parts) {
    ctx.drawImage(p.el, 0, Math.round(y * k), Math.round(p.w * k), Math.round(p.h * k));
    y += p.h + GAP;
  }
  const url = canvas.toDataURL("image/jpeg", 0.9);
  return { mime: "image/jpeg", base64: url.slice(url.indexOf(",") + 1) };
}

/** Reads a pasted or picked picture. */
export function readImage(file: File): Promise<EncodedImage> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const url = String(reader.result);
      resolve({ mime: file.type, base64: url.slice(url.indexOf(",") + 1) });
    };
    reader.onerror = () => reject(new Error("图片无法读取"));
    reader.readAsDataURL(file);
  });
}

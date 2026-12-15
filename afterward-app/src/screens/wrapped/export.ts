// A card's SVG drawn to a PNG, on this Mac. Works within the content security policy: a data: image, no network.
import { call } from "../../api";
import { HEIGHT, WIDTH } from "./cards";

/** The drawing as a standalone file: theme variables replaced with their current values, since it has no stylesheet. */
function standalone(svg: SVGSVGElement): string {
  const theme = getComputedStyle(document.documentElement);
  return new XMLSerializer().serializeToString(svg)
    .replace(/var\((--[\w-]+)\)/g, (_, name: string) => theme.getPropertyValue(name).trim().replace(/"/g, "'"));
}

export async function toPng(svg: SVGSVGElement): Promise<Blob> {
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(standalone(svg))}`;
  await image.decode();
  const canvas = Object.assign(document.createElement("canvas"), { width: WIDTH, height: HEIGHT });
  canvas.getContext("2d")!.drawImage(image, 0, 0, WIDTH, HEIGHT);
  return new Promise((done, fail) => canvas.toBlob((b) => (b ? done(b) : fail(new Error("The picture could not be made."))), "image/png"));
}

const base64 = (blob: Blob) => new Promise<string>((done, fail) => {
  const r = new FileReader();
  r.onload = () => done(String(r.result).split(",")[1]);
  r.onerror = () => fail(r.error);
  r.readAsDataURL(blob);
});

/** Saves to Downloads and says where. In a browser it is an ordinary download. */
export async function save(svg: SVGSVGElement, name: string): Promise<string> {
  const png = await toPng(svg);
  if ("__TAURI_INTERNALS__" in window) {
    const r = await call<{ path: string }>("wrapped", "save_image", { name, png: await base64(png) });
    return `Saved to ${r.data.path.replace(/^\/Users\/[^/]+/, "~")}`;
  }
  const url = URL.createObjectURL(png);
  const a = Object.assign(document.createElement("a"), { href: url, download: `${name}.png` });
  document.body.appendChild(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return `Downloaded ${name}.png`;
}

/** Must be called straight from a click: WebKit only allows the clipboard then, so the picture is handed over as a promise. */
export async function copy(svg: SVGSVGElement): Promise<string> {
  await navigator.clipboard.write([new ClipboardItem({ "image/png": toPng(svg) })]);
  return "Copied. Paste it anywhere.";
}

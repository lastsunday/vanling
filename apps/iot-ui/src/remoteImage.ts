/** Browser-side raster helpers shared by the mirror and scene renderers. */

export const REMOTE_DEFAULT_WIDTH = 320;
export const REMOTE_DEFAULT_HEIGHT = 240;

export function sizeCanvas(
  canvas: HTMLCanvasElement | null,
  width: number,
  height: number,
): CanvasRenderingContext2D | null {
  if (!canvas) {
    return null;
  }
  if (canvas.width !== width) {
    canvas.width = width;
  }
  if (canvas.height !== height) {
    canvas.height = height;
  }
  return canvas.getContext('2d');
}

export function showImageData(
  canvas: HTMLCanvasElement | null,
  image: ImageData,
): boolean {
  const context = sizeCanvas(canvas, image.width, image.height);
  if (!context) {
    return false;
  }
  context.putImageData(image, 0, 0);
  return true;
}

function imageToImageData(
  source: CanvasImageSource,
  width: number,
  height: number,
): ImageData | null {
  if (typeof document === 'undefined' || width <= 0 || height <= 0) {
    return null;
  }
  try {
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext('2d');
    if (!context) {
      return null;
    }
    context.drawImage(source, 0, 0, width, height);
    return context.getImageData(0, 0, width, height);
  } catch {
    return null;
  }
}

export function imageDataToCanvas(data: ImageData): HTMLCanvasElement | null {
  if (typeof document === 'undefined') {
    return null;
  }
  try {
    const canvas = document.createElement('canvas');
    canvas.width = data.width;
    canvas.height = data.height;
    const context = canvas.getContext('2d');
    if (!context) {
      return null;
    }
    context.putImageData(data, 0, 0);
    return canvas;
  } catch {
    return null;
  }
}

/** Decodes a JPEG keyframe/key into RGBA pixels without exposing a device URL. */
export async function decodeJpegImage(bytes: Uint8Array): Promise<ImageData | null> {
  const blob = new Blob([Uint8Array.from(bytes)], { type: 'image/jpeg' });
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(blob);
      const data = imageToImageData(bitmap, bitmap.width, bitmap.height);
      if (typeof bitmap.close === 'function') {
        bitmap.close();
      }
      if (data) {
        return data;
      }
    } catch {
      // Fall through to the Image element path (or report an undecodable frame).
    }
  }
  if (typeof Image === 'undefined' || typeof URL === 'undefined') {
    return null;
  }
  const url = URL.createObjectURL(blob);
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => {
      const width = image.naturalWidth || image.width;
      const height = image.naturalHeight || image.height;
      const data = imageToImageData(image, width, height);
      URL.revokeObjectURL(url);
      resolve(data);
    };
    image.onerror = () => {
      URL.revokeObjectURL(url);
      resolve(null);
    };
    image.src = url;
  });
}

/** Maps pointer coordinates from a scaled CSS box back to device pixels. */
export function toDevicePoint(
  clientX: number,
  clientY: number,
  rect: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>,
  width: number,
  height: number,
): { x: number; y: number } {
  const scaleX = width / (rect.width > 0 ? rect.width : width);
  const scaleY = height / (rect.height > 0 ? rect.height : height);
  return {
    x: Math.max(0, Math.min(width - 1, Math.floor((clientX - rect.left) * scaleX))),
    y: Math.max(0, Math.min(height - 1, Math.floor((clientY - rect.top) * scaleY))),
  };
}

/**
 * Converts PNG/WebP/other browser-decodable image blobs into a JPEG File
 * flattened onto a white (#FFFFFF) background so transparent pixels do not turn black.
 * Runs purely client-side to keep Hack Club Nest backend RAM usage minimal.
 */
export async function convertBlobToJpegFile(
	blob: Blob,
	originalFilename: string,
	quality = 0.92
): Promise<File> {
	const jpegName = toJpegFilename(originalFilename);

	const { source, width, height, cleanup } = await loadDrawableImage(blob);
	try {
		const canvas = document.createElement('canvas');
		canvas.width = width;
		canvas.height = height;

		const ctx = canvas.getContext('2d');
		if (!ctx) {
			throw new Error('Browser tidak mendukung Canvas 2D untuk konversi JPEG.');
		}

		ctx.fillStyle = '#FFFFFF';
		ctx.fillRect(0, 0, width, height);
		ctx.drawImage(source, 0, 0, width, height);

		const jpegBlob = await new Promise<Blob>((resolve, reject) => {
			canvas.toBlob(
				(out) => {
					if (out) resolve(out);
					else reject(new Error('Gagal mengenkode gambar menjadi JPEG.'));
				},
				'image/jpeg',
				quality
			);
		});

		return new File([jpegBlob], jpegName, { type: 'image/jpeg' });
	} finally {
		cleanup();
	}
}

export function toJpegFilename(filename: string): string {
	const trimmed = filename.trim() || 'slide.jpg';
	const stripped = trimmed.replace(/\.(png|webp|jpeg|jpg)$/i, '');
	return `${stripped || 'slide'}.jpg`;
}

async function loadDrawableImage(blob: Blob): Promise<{
	source: CanvasImageSource;
	width: number;
	height: number;
	cleanup: () => void;
}> {
	if (typeof createImageBitmap === 'function') {
		try {
			const bitmap = await createImageBitmap(blob);
			return {
				source: bitmap,
				width: bitmap.width,
				height: bitmap.height,
				cleanup: () => bitmap.close()
			};
		} catch {
			// Fall back to HTMLImageElement
		}
	}

	const url = URL.createObjectURL(blob);
	const img = await new Promise<HTMLImageElement>((resolve, reject) => {
		const el = new Image();
		el.onload = () => resolve(el);
		el.onerror = () => reject(new Error('Gagal membaca gambar untuk dikonversi ke JPEG.'));
		el.src = url;
	});

	return {
		source: img,
		width: img.naturalWidth || img.width,
		height: img.naturalHeight || img.height,
		cleanup: () => URL.revokeObjectURL(url)
	};
}

import { useEffect, useRef, useState } from 'react';
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Slider,
  Text,
  tokens,
} from '@fluentui/react-components';
import { ArrowUploadRegular, CheckmarkRegular, DeleteRegular } from '@fluentui/react-icons';

interface AvatarCropModalProps {
  open: boolean;
  initialAvatar?: string | null;
  displayName: string;
  onClose: () => void;
  onConfirm: (dataUrl: string | null) => void | Promise<void>;
}

const VIEWPORT_SIZE = 240;
const EXPORT_SIZE = 256;
const MAX_DATA_URL_LEN = 195_000;

export function AvatarCropModal({
  open,
  initialAvatar,
  displayName,
  onClose,
  onConfirm,
}: AvatarCropModalProps) {
  const fileInputRef = useRef<HTMLInputElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const dragRef = useRef<{ active: boolean; lastX: number; lastY: number }>({
    active: false,
    lastX: 0,
    lastY: 0,
  });

  const [sourceUrl, setSourceUrl] = useState<string | null>(null);
  const [zoom, setZoom] = useState<number>(1);
  const [offset, setOffset] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [imgReady, setImgReady] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setZoom(1);
    setOffset({ x: 0, y: 0 });
    setSourceUrl(initialAvatar ?? null);
    setImgReady(false);
    imgRef.current = null;
  }, [open, initialAvatar]);

  useEffect(() => {
    if (!open || !sourceUrl) {
      imgRef.current = null;
      setImgReady(false);
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      imgRef.current = img;
      setImgReady(true);
    };
    img.onerror = () => {
      if (cancelled) return;
      imgRef.current = null;
      setImgReady(false);
      setError('No se pudo cargar la imagen seleccionada.');
    };
    img.src = sourceUrl;
    return () => {
      cancelled = true;
    };
  }, [open, sourceUrl]);

  useEffect(() => {
    if (!open) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.clearRect(0, 0, VIEWPORT_SIZE, VIEWPORT_SIZE);
    ctx.fillStyle = '#1e293b';
    ctx.fillRect(0, 0, VIEWPORT_SIZE, VIEWPORT_SIZE);

    const img = imgRef.current;
    if (img && imgReady && img.width > 0 && img.height > 0) {
      const baseScale = Math.max(VIEWPORT_SIZE / img.width, VIEWPORT_SIZE / img.height);
      const scale = baseScale * zoom;
      const drawW = img.width * scale;
      const drawH = img.height * scale;
      const dx = (VIEWPORT_SIZE - drawW) / 2 + offset.x;
      const dy = (VIEWPORT_SIZE - drawH) / 2 + offset.y;

      ctx.save();
      ctx.beginPath();
      ctx.arc(VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2 - 4, 0, Math.PI * 2);
      ctx.clip();
      ctx.drawImage(img, dx, dy, drawW, drawH);
      ctx.restore();
    } else {
      const initials = displayName
        .split(/\s+/)
        .filter(Boolean)
        .slice(0, 2)
        .map((p) => p[0]?.toUpperCase() ?? '')
        .join('') || 'RH';
      ctx.fillStyle = '#0e7490';
      ctx.beginPath();
      ctx.arc(VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2 - 8, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#ffffff';
      ctx.font = '600 56px "Segoe UI", system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(initials, VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2);
    }

    ctx.strokeStyle = 'rgba(255,255,255,0.85)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2, VIEWPORT_SIZE / 2 - 4, 0, Math.PI * 2);
    ctx.stroke();
  }, [open, imgReady, zoom, offset, displayName, sourceUrl]);

  const handleFileSelected = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (!file.type.startsWith('image/')) {
      setError('Seleccione un archivo de imagen válido (PNG, JPG o WebP).');
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        setError(null);
        setZoom(1);
        setOffset({ x: 0, y: 0 });
        setSourceUrl(reader.result);
      }
    };
    reader.onerror = () => setError('Error leyendo el archivo seleccionado.');
    reader.readAsDataURL(file);
  };

  const renderExportDataUrl = (): string | null => {
    const img = imgRef.current;
    if (!img || !imgReady) return sourceUrl;

    const sizes = [EXPORT_SIZE, 192, 144];
    for (const dim of sizes) {
      const out = document.createElement('canvas');
      out.width = dim;
      out.height = dim;
      const ctx = out.getContext('2d');
      if (!ctx) continue;

      const ratio = dim / VIEWPORT_SIZE;
      const baseScale = Math.max(VIEWPORT_SIZE / img.width, VIEWPORT_SIZE / img.height);
      const scale = baseScale * zoom * ratio;
      const drawW = img.width * scale;
      const drawH = img.height * scale;
      const dx = (dim - drawW) / 2 + offset.x * ratio;
      const dy = (dim - drawH) / 2 + offset.y * ratio;

      ctx.beginPath();
      ctx.arc(dim / 2, dim / 2, dim / 2, 0, Math.PI * 2);
      ctx.clip();
      ctx.drawImage(img, dx, dy, drawW, drawH);

      const webp = out.toDataURL('image/webp', 0.85);
      if (webp.startsWith('data:image/webp') && webp.length <= MAX_DATA_URL_LEN) {
        return webp;
      }
      const png = out.toDataURL('image/png');
      if (png.length <= MAX_DATA_URL_LEN) {
        return png;
      }
    }
    throw new Error('La imagen recortada supera el límite de 150 KB; pruebe otra foto.');
  };

  const handleSave = async () => {
    setError(null);
    setSaving(true);
    try {
      const finalUrl = sourceUrl ? renderExportDataUrl() : null;
      await onConfirm(finalUrl);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo guardar el avatar.');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(_, d) => !d.open && !saving && onClose()}>
      <DialogSurface style={{ maxWidth: '420px', width: '94vw' }}>
        <DialogBody>
          <DialogTitle>Foto de perfil circular</DialogTitle>
          <DialogContent style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: '12px' }}>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              style={{ display: 'none' }}
              onChange={handleFileSelected}
            />

            <canvas
              ref={canvasRef}
              width={VIEWPORT_SIZE}
              height={VIEWPORT_SIZE}
              style={{
                borderRadius: '8px',
                cursor: imgReady ? 'grab' : 'default',
                touchAction: 'none',
                border: `1px solid ${tokens.colorNeutralStroke2}`,
              }}
              onPointerDown={(e) => {
                if (!imgReady) return;
                e.currentTarget.setPointerCapture(e.pointerId);
                dragRef.current = { active: true, lastX: e.clientX, lastY: e.clientY };
              }}
              onPointerMove={(e) => {
                if (!dragRef.current.active) return;
                const dx = e.clientX - dragRef.current.lastX;
                const dy = e.clientY - dragRef.current.lastY;
                dragRef.current.lastX = e.clientX;
                dragRef.current.lastY = e.clientY;
                setOffset((prev) => ({
                  x: Math.max(-180, Math.min(180, prev.x + dx)),
                  y: Math.max(-180, Math.min(180, prev.y + dy)),
                }));
              }}
              onPointerUp={() => {
                dragRef.current.active = false;
              }}
              onPointerCancel={() => {
                dragRef.current.active = false;
              }}
            />

            <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
              {imgReady ? 'Arrastre la imagen para encuadrar y ajuste el zoom.' : 'Suba una imagen local (PNG, JPG o WebP).'}
            </Text>

            <div style={{ display: 'flex', alignItems: 'center', gap: '10px', width: '100%' }}>
              <Text size={200}>Zoom</Text>
              <Slider
                min={1}
                max={3}
                step={0.05}
                value={zoom}
                disabled={!imgReady}
                onChange={(_, d) => setZoom(d.value)}
                style={{ flex: 1 }}
              />
              <Text size={200} className="mono-num" style={{ minWidth: '38px', textAlign: 'right' }}>
                {zoom.toFixed(1)}×
              </Text>
            </div>

            <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', justifyContent: 'center' }}>
              <Button
                appearance="outline"
                size="small"
                icon={<ArrowUploadRegular />}
                onClick={() => fileInputRef.current?.click()}
              >
                Elegir imagen…
              </Button>
              {sourceUrl && (
                <Button
                  appearance="subtle"
                  size="small"
                  icon={<DeleteRegular />}
                  onClick={() => {
                    setSourceUrl(null);
                    imgRef.current = null;
                    setImgReady(false);
                  }}
                >
                  Quitar foto
                </Button>
              )}
            </div>

            {error && (
              <Text size={200} style={{ color: tokens.colorPaletteRedForeground1 }}>
                {error}
              </Text>
            )}
          </DialogContent>
          <DialogActions>
            <Button appearance="secondary" onClick={onClose} disabled={saving}>
              Cancelar
            </Button>
            <Button appearance="primary" icon={<CheckmarkRegular />} onClick={handleSave} disabled={saving}>
              {saving ? 'Guardando…' : 'Aplicar foto'}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

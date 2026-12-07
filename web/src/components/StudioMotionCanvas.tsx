import { useEffect, useMemo, useRef, useState } from 'react';

export type StudioMotionLayout = 'library' | 'discovery' | 'classic';

export interface StudioMotionCanvasProps {
  isPlaying: boolean;
  accentColor: string;
  energyLevel?: number;
  currentTitle?: string;
  currentArtist?: string;
  layout?: StudioMotionLayout;
}

type RgbTuple = readonly [number, number, number];

const RPM_33_RAD_PER_SEC = ((33 + 1 / 3) / 60) * Math.PI * 2;
const CANVAS_WIDTH = 276;
const CANVAS_HEIGHT = 176;
const DEFAULT_ACCENT_RGB: RgbTuple = [30, 215, 96];

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) {
    return min;
  }
  return Math.min(max, Math.max(min, value));
}

function parseAccentRgb(hexOrColor: string): RgbTuple {
  const trimmed = hexOrColor.trim();
  const hexMatch = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(trimmed);
  if (hexMatch) {
    let hex = hexMatch[1];
    if (hex.length === 3) {
      hex = hex
        .split('')
        .map((c) => c + c)
        .join('');
    }
    return [
      Number.parseInt(hex.slice(0, 2), 16),
      Number.parseInt(hex.slice(2, 4), 16),
      Number.parseInt(hex.slice(4, 6), 16),
    ];
  }
  return DEFAULT_ACCENT_RGB;
}

function rgbaFromRgb(rgb: RgbTuple, alpha: number): string {
  const safeAlpha = clamp(alpha, 0, 1);
  return `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${safeAlpha.toFixed(3)})`;
}

function getPrefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function drawTurntableFrame(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  angle: number,
  armProgress: number,
  energy: number,
  accentColor: string,
  accentRgb: RgbTuple,
  isPlaying: boolean,
): void {
  ctx.clearRect(0, 0, width, height);

  const chassisGrad = ctx.createLinearGradient(0, 0, width, height);
  chassisGrad.addColorStop(0, '#131318');
  chassisGrad.addColorStop(0.5, '#0C0C10');
  chassisGrad.addColorStop(1, '#08080B');
  ctx.fillStyle = chassisGrad;
  ctx.fillRect(0, 0, width, height);

  ctx.strokeStyle = 'rgba(255, 255, 255, 0.05)';
  ctx.lineWidth = 1;
  ctx.strokeRect(0.5, 0.5, width - 1, height - 1);

  const cx = width * 0.41;
  const cy = height * 0.51;
  const outerRadius = Math.min(width * 0.34, height * 0.43);

  const pulseEnergy = isPlaying ? clamp(energy, 0.12, 1) : 0;
  const ringRadius = outerRadius + 7.5;

  ctx.beginPath();
  ctx.arc(cx, cy, ringRadius, 0, Math.PI * 2);
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.06)';
  ctx.lineWidth = 1;
  ctx.stroke();

  if (pulseEnergy > 0.01) {
    const glowRadius = ringRadius + pulseEnergy * 2.4;
    ctx.beginPath();
    ctx.arc(cx, cy, glowRadius, 0, Math.PI * 2);
    ctx.strokeStyle = rgbaFromRgb(accentRgb, 0.16 + pulseEnergy * 0.28);
    ctx.lineWidth = 1.2 + pulseEnergy * 1.1;
    ctx.stroke();

    const segments = 36;
    const step = (Math.PI * 2) / segments;
    for (let i = 0; i < segments; i += 1) {
      const harmonic = 0.5 + 0.5 * Math.sin(angle * 2.2 + i * 0.55);
      const segAlpha = (0.14 + harmonic * 0.42) * pulseEnergy;
      const start = i * step + angle * 0.2;
      const end = start + step * 0.48;
      ctx.beginPath();
      ctx.arc(cx, cy, ringRadius + 1.5 + harmonic * pulseEnergy * 2, start, end);
      ctx.strokeStyle = rgbaFromRgb(accentRgb, segAlpha);
      ctx.lineWidth = 1.1;
      ctx.stroke();
    }
  } else {
    ctx.beginPath();
    ctx.arc(cx, cy, ringRadius, -Math.PI * 0.72, -Math.PI * 0.18);
    ctx.strokeStyle = rgbaFromRgb(accentRgb, 0.28);
    ctx.lineWidth = 1.2;
    ctx.stroke();
  }

  ctx.beginPath();
  ctx.arc(cx, cy + 2, outerRadius + 2.5, 0, Math.PI * 2);
  ctx.fillStyle = 'rgba(0, 0, 0, 0.65)';
  ctx.fill();

  const rimGrad = ctx.createLinearGradient(
    cx - outerRadius,
    cy - outerRadius,
    cx + outerRadius,
    cy + outerRadius,
  );
  rimGrad.addColorStop(0, '#4A4A56');
  rimGrad.addColorStop(0.28, '#23232B');
  rimGrad.addColorStop(0.7, '#121217');
  rimGrad.addColorStop(1, '#32323C');
  ctx.beginPath();
  ctx.arc(cx, cy, outerRadius, 0, Math.PI * 2);
  ctx.fillStyle = rimGrad;
  ctx.fill();

  const strobeRadius = outerRadius - 2.3;
  const strobeDots = 48;
  for (let i = 0; i < strobeDots; i += 1) {
    const theta = angle + (i / strobeDots) * Math.PI * 2;
    const dx = cx + Math.cos(theta) * strobeRadius;
    const dy = cy + Math.sin(theta) * strobeRadius;
    ctx.beginPath();
    ctx.arc(dx, dy, 0.65, 0, Math.PI * 2);
    ctx.fillStyle = i % 2 === 0 ? 'rgba(220, 224, 232, 0.34)' : 'rgba(220, 224, 232, 0.14)';
    ctx.fill();
  }

  const platterRadius = outerRadius - 5;
  const vinylGrad = ctx.createRadialGradient(
    cx - platterRadius * 0.25,
    cy - platterRadius * 0.28,
    platterRadius * 0.08,
    cx,
    cy,
    platterRadius,
  );
  vinylGrad.addColorStop(0, '#1D1D24');
  vinylGrad.addColorStop(0.42, '#101015');
  vinylGrad.addColorStop(0.84, '#0A0A0E');
  vinylGrad.addColorStop(1, '#16161D');
  ctx.beginPath();
  ctx.arc(cx, cy, platterRadius, 0, Math.PI * 2);
  ctx.fillStyle = vinylGrad;
  ctx.fill();

  ctx.save();
  ctx.beginPath();
  ctx.arc(cx, cy, platterRadius, 0, Math.PI * 2);
  ctx.clip();

  const sheenShift = Math.sin(angle * 2) * 0.06;
  const drawSheenFan = (baseAngle: number, alpha: number) => {
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.arc(cx, cy, platterRadius, baseAngle - 0.24, baseAngle + 0.24);
    ctx.closePath();
    const fanGrad = ctx.createRadialGradient(cx, cy, platterRadius * 0.22, cx, cy, platterRadius);
    fanGrad.addColorStop(0, 'rgba(255, 255, 255, 0)');
    fanGrad.addColorStop(0.55, `rgba(255, 255, 255, ${alpha})`);
    fanGrad.addColorStop(1, 'rgba(255, 255, 255, 0)');
    ctx.fillStyle = fanGrad;
    ctx.fill();
  };
  drawSheenFan(-Math.PI * 0.72 + sheenShift, 0.075);
  drawSheenFan(Math.PI * 0.28 + sheenShift, 0.055);
  ctx.restore();

  const labelRadius = platterRadius * 0.34;
  const grooveCount = 13;
  for (let i = 0; i < grooveCount; i += 1) {
    const t = (i + 1) / (grooveCount + 1);
    const r = labelRadius + 4 + t * (platterRadius - labelRadius - 7);
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.strokeStyle = i % 3 === 0 ? 'rgba(255, 255, 255, 0.065)' : 'rgba(255, 255, 255, 0.03)';
    ctx.lineWidth = 0.65;
    ctx.stroke();

    if (i % 2 === 0) {
      const arcStart = angle + i * 0.72;
      ctx.beginPath();
      ctx.arc(cx, cy, r, arcStart, arcStart + 0.55);
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.11)';
      ctx.lineWidth = 0.75;
      ctx.stroke();
    }
  }

  const labelGrad = ctx.createRadialGradient(
    cx - labelRadius * 0.2,
    cy - labelRadius * 0.2,
    1,
    cx,
    cy,
    labelRadius,
  );
  labelGrad.addColorStop(0, '#22222A');
  labelGrad.addColorStop(1, '#14141A');
  ctx.beginPath();
  ctx.arc(cx, cy, labelRadius, 0, Math.PI * 2);
  ctx.fillStyle = labelGrad;
  ctx.fill();

  ctx.beginPath();
  ctx.arc(cx, cy, labelRadius - 1.5, 0, Math.PI * 2);
  ctx.strokeStyle = rgbaFromRgb(accentRgb, isPlaying ? 0.85 : 0.42);
  ctx.lineWidth = 1.2;
  ctx.stroke();

  const indexX = cx + Math.cos(angle) * (labelRadius - 6);
  const indexY = cy + Math.sin(angle) * (labelRadius - 6);
  ctx.beginPath();
  ctx.arc(indexX, indexY, 1.3, 0, Math.PI * 2);
  ctx.fillStyle = rgbaFromRgb(accentRgb, isPlaying ? 0.95 : 0.5);
  ctx.fill();

  ctx.beginPath();
  ctx.arc(cx, cy, 4.6, 0, Math.PI * 2);
  ctx.fillStyle = '#09090C';
  ctx.fill();

  const spindleGrad = ctx.createRadialGradient(cx - 1.2, cy - 1.2, 0.4, cx, cy, 3.2);
  spindleGrad.addColorStop(0, '#F0F2F7');
  spindleGrad.addColorStop(0.55, '#9DA3B0');
  spindleGrad.addColorStop(1, '#4C505A');
  ctx.beginPath();
  ctx.arc(cx, cy, 3.2, 0, Math.PI * 2);
  ctx.fillStyle = spindleGrad;
  ctx.fill();

  const pivotX = width * 0.84;
  const pivotY = height * 0.24;
  const restAngle = Math.PI * 0.56;
  const playAngle = Math.PI * 0.695;
  const armAngle = restAngle + (playAngle - restAngle) * clamp(armProgress, 0, 1);

  const restX = pivotX + Math.cos(restAngle) * 58;
  const restY = pivotY + Math.sin(restAngle) * 58;
  ctx.beginPath();
  ctx.arc(restX, restY, 4.2, 0, Math.PI * 2);
  ctx.fillStyle = '#18181F';
  ctx.fill();
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
  ctx.lineWidth = 1;
  ctx.stroke();

  const baseGrad = ctx.createRadialGradient(pivotX - 4, pivotY - 4, 2, pivotX, pivotY, 18);
  baseGrad.addColorStop(0, '#30313A');
  baseGrad.addColorStop(0.6, '#18181F');
  baseGrad.addColorStop(1, '#0F0F14');
  ctx.beginPath();
  ctx.arc(pivotX, pivotY, 17, 0, Math.PI * 2);
  ctx.fillStyle = baseGrad;
  ctx.fill();
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
  ctx.lineWidth = 1;
  ctx.stroke();

  ctx.beginPath();
  ctx.arc(pivotX, pivotY, 11.5, 0, Math.PI * 2);
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.1)';
  ctx.lineWidth = 0.8;
  ctx.stroke();

  const ledX = pivotX - 15;
  const ledY = pivotY + 14;
  ctx.beginPath();
  ctx.arc(ledX, ledY, 2, 0, Math.PI * 2);
  ctx.fillStyle = isPlaying ? accentColor : 'rgba(164, 164, 176, 0.32)';
  ctx.fill();

  const armLength = Math.min(width, height) * 0.56;
  const backLength = 18;
  const bendRatio = 0.78;
  const bendX = pivotX + Math.cos(armAngle) * (armLength * bendRatio);
  const bendY = pivotY + Math.sin(armAngle) * (armLength * bendRatio);
  const headAngle = armAngle + 0.24;
  const tipX = bendX + Math.cos(headAngle) * (armLength * (1 - bendRatio));
  const tipY = bendY + Math.sin(headAngle) * (armLength * (1 - bendRatio));
  const tailX = pivotX - Math.cos(armAngle) * backLength;
  const tailY = pivotY - Math.sin(armAngle) * backLength;

  ctx.save();
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';

  ctx.beginPath();
  ctx.moveTo(tailX + 2.5, tailY + 4.5);
  ctx.lineTo(bendX + 2.5, bendY + 4.5);
  ctx.lineTo(tipX + 2.5, tipY + 4.5);
  ctx.strokeStyle = 'rgba(0, 0, 0, 0.45)';
  ctx.lineWidth = 4.2;
  ctx.stroke();

  const armGrad = ctx.createLinearGradient(pivotX, pivotY, tipX, tipY);
  armGrad.addColorStop(0, '#D4D8E1');
  armGrad.addColorStop(0.5, '#9BA1AE');
  armGrad.addColorStop(1, '#E1E5ED');
  ctx.beginPath();
  ctx.moveTo(tailX, tailY);
  ctx.lineTo(bendX, bendY);
  ctx.lineTo(tipX, tipY);
  ctx.strokeStyle = armGrad;
  ctx.lineWidth = 3.2;
  ctx.stroke();

  ctx.beginPath();
  ctx.moveTo(tailX, tailY);
  ctx.lineTo(bendX, bendY);
  ctx.lineTo(tipX, tipY);
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.48)';
  ctx.lineWidth = 0.9;
  ctx.stroke();

  ctx.save();
  ctx.translate(tailX, tailY);
  ctx.rotate(armAngle);
  const cwGrad = ctx.createLinearGradient(-4, -5, 4, 5);
  cwGrad.addColorStop(0, '#B8BECB');
  cwGrad.addColorStop(0.5, '#646A76');
  cwGrad.addColorStop(1, '#9BA1AE');
  ctx.fillStyle = cwGrad;
  ctx.fillRect(-5, -4.5, 10, 9);
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.22)';
  ctx.lineWidth = 0.6;
  ctx.strokeRect(-5, -4.5, 10, 9);
  ctx.restore();

  ctx.save();
  ctx.translate(tipX, tipY);
  ctx.rotate(headAngle);
  ctx.fillStyle = '#1E1F27';
  ctx.fillRect(-2, -3.5, 14, 7);
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.25)';
  ctx.lineWidth = 0.7;
  ctx.strokeRect(-2, -3.5, 14, 7);
  ctx.fillStyle = isPlaying ? accentColor : '#858594';
  ctx.fillRect(8.5, -1.3, 2.5, 2.6);
  ctx.restore();

  const capGrad = ctx.createRadialGradient(pivotX - 2, pivotY - 2, 1, pivotX, pivotY, 7.5);
  capGrad.addColorStop(0, '#EEF1F6');
  capGrad.addColorStop(0.55, '#9DA3B0');
  capGrad.addColorStop(1, '#494D58');
  ctx.beginPath();
  ctx.arc(pivotX, pivotY, 7, 0, Math.PI * 2);
  ctx.fillStyle = capGrad;
  ctx.fill();
  ctx.restore();
}

export function StudioMotionCanvas({
  isPlaying,
  accentColor,
  energyLevel = 0.45,
  currentTitle,
  currentArtist,
  layout = 'library',
}: StudioMotionCanvasProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const angleRef = useRef<number>(0.42);
  const armProgressRef = useRef<number>(isPlaying ? 1 : 0);
  const energyRef = useRef<number>(clamp(energyLevel, 0, 1));
  const targetEnergyRef = useRef<number>(clamp(energyLevel, 0, 1));
  const [reducedMotion, setReducedMotion] = useState<boolean>(getPrefersReducedMotion);
  const [isVisible, setIsVisible] = useState<boolean>(true);
  const [isTabVisible, setIsTabVisible] = useState<boolean>(() =>
    typeof document === 'undefined' ? true : !document.hidden,
  );

  const accentRgb = useMemo(() => parseAccentRgb(accentColor), [accentColor]);

  targetEnergyRef.current = clamp(energyLevel, 0, 1);

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return undefined;
    }
    const mql = window.matchMedia('(prefers-reduced-motion: reduce)');
    setReducedMotion(mql.matches);
    const onChange = (event: MediaQueryListEvent): void => {
      setReducedMotion(event.matches);
    };
    if (typeof mql.addEventListener === 'function') {
      mql.addEventListener('change', onChange);
      return () => mql.removeEventListener('change', onChange);
    }
    if (typeof mql.addListener === 'function') {
      mql.addListener(onChange);
      return () => mql.removeListener(onChange);
    }
    return undefined;
  }, []);

  useEffect(() => {
    const node = containerRef.current;
    if (!node || typeof IntersectionObserver !== 'function') {
      return undefined;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0];
        if (entry) {
          setIsVisible(entry.isIntersecting);
        }
      },
      { threshold: 0.01 },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (typeof document === 'undefined') {
      return undefined;
    }
    const onVisibilityChange = (): void => {
      setIsTabVisible(!document.hidden);
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => document.removeEventListener('visibilitychange', onVisibilityChange);
  }, []);

  const shouldAnimate = isPlaying && !reducedMotion && isVisible && isTabVisible;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return undefined;
    }

    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = canvas.getContext('2d');
    } catch {
      ctx = null;
    }
    if (!ctx) {
      return undefined;
    }

    const dpr =
      typeof window !== 'undefined' ? Math.min(window.devicePixelRatio || 1, 2) : 1;
    canvas.width = Math.round(CANVAS_WIDTH * dpr);
    canvas.height = Math.round(CANVAS_HEIGHT * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const drawStatic = (): void => {
      if (!ctx) {
        return;
      }
      armProgressRef.current = isPlaying ? 1 : 0;
      energyRef.current = isPlaying ? targetEnergyRef.current : 0;
      drawTurntableFrame(
        ctx,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
        angleRef.current,
        armProgressRef.current,
        energyRef.current,
        accentColor,
        accentRgb,
        isPlaying,
      );
    };

    if (
      !shouldAnimate ||
      typeof window === 'undefined' ||
      typeof window.requestAnimationFrame !== 'function'
    ) {
      drawStatic();
      return undefined;
    }

    let cancelled = false;
    let rafId: number | null = null;
    let lastTimestamp = 0;

    const tick = (timestamp: number): void => {
      if (cancelled || !ctx) {
        return;
      }
      const dt =
        lastTimestamp === 0 ? 1 / 60 : Math.min((timestamp - lastTimestamp) / 1000, 0.05);
      lastTimestamp = timestamp;

      angleRef.current = (angleRef.current + RPM_33_RAD_PER_SEC * dt) % (Math.PI * 2);
      armProgressRef.current += (1 - armProgressRef.current) * Math.min(1, dt * 8);
      const targetEnergy = Math.max(0.2, targetEnergyRef.current);
      energyRef.current += (targetEnergy - energyRef.current) * Math.min(1, dt * 7);

      drawTurntableFrame(
        ctx,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
        angleRef.current,
        armProgressRef.current,
        energyRef.current,
        accentColor,
        accentRgb,
        true,
      );

      if (!cancelled) {
        rafId = window.requestAnimationFrame(tick);
      }
    };

    rafId = window.requestAnimationFrame(tick);

    return () => {
      cancelled = true;
      if (rafId !== null && typeof window.cancelAnimationFrame === 'function') {
        window.cancelAnimationFrame(rafId);
      }
    };
  }, [shouldAnimate, isPlaying, accentColor, accentRgb, layout]);

  useEffect(() => {
    if (shouldAnimate) {
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = canvas.getContext('2d');
    } catch {
      ctx = null;
    }
    if (!ctx) {
      return;
    }
    const dpr =
      typeof window !== 'undefined' ? Math.min(window.devicePixelRatio || 1, 2) : 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawTurntableFrame(
      ctx,
      CANVAS_WIDTH,
      CANVAS_HEIGHT,
      angleRef.current,
      isPlaying ? 1 : 0,
      isPlaying ? clamp(energyLevel, 0, 1) : 0,
      accentColor,
      accentRgb,
      isPlaying,
    );
  }, [energyLevel, isPlaying, accentColor, accentRgb, shouldAnimate]);

  const layoutLabel =
    layout === 'discovery' ? 'DISCOVERY' : layout === 'classic' ? 'CLASSIC' : 'LIBRARY';

  return (
    <div
      ref={containerRef}
      className="studio-motion-plate"
      data-playing={isPlaying ? 'true' : 'false'}
      data-layout={layout}
    >
      <canvas
        ref={canvasRef}
        width={CANVAS_WIDTH}
        height={CANVAS_HEIGHT}
        role="img"
        aria-label={
          isPlaying
            ? `Anodized studio turntable spinning at 33 1/3 RPM${currentTitle ? `, playing ${currentTitle}` : ''}`
            : 'Anodized studio turntable paused'
        }
        className="studio-motion-canvas"
      />

      {(currentTitle || currentArtist) && (
        <div className="studio-motion-caption">
          <div className="studio-motion-track">
            <span
              aria-hidden="true"
              className={`studio-motion-dot${isPlaying ? ' is-playing' : ''}`}
            />
            <div className="studio-motion-meta">
              {currentTitle && (
                <div className="studio-motion-title">{currentTitle}</div>
              )}
              {currentArtist && (
                <div className="studio-motion-artist">{currentArtist}</div>
              )}
            </div>
          </div>
          <div className="studio-motion-readout tabular-nums">
            <div className={isPlaying ? 'studio-motion-rpm is-playing' : 'studio-motion-rpm'}>
              {isPlaying ? '33⅓ RPM' : 'STANDBY'}
            </div>
            <div>{layoutLabel}</div>
          </div>
        </div>
      )}
    </div>
  );
}

export default StudioMotionCanvas;

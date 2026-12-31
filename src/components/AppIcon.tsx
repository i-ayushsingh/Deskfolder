// ============================================================
// DeskFolder — AppIcon Renderer
// ============================================================

import React, { useEffect, useState } from "react";
import { AlertTriangle, AppWindow } from "lucide-react";
import { parseIcon } from "../lib/icons";
import clsx from "clsx";

interface AppIconProps {
  /** Icon source string (emoji:*, icon:*, file:*, asset:*, data:*) */
  value: string;
  /** Size in pixels (default 56) */
  size?: number;
  /** Container shape */
  shape?: string;
  /** Missing app status */
  missing?: boolean;
  /** Custom className */
  className?: string;
}

export const AppIcon: React.FC<AppIconProps> = React.memo(({
  value,
  size = 56,
  shape = "rounded-df-md",
  missing = false,
  className,
}) => {
  const [imgError, setImgError] = useState(false);

  useEffect(() => {
    setImgError(false);
  }, [value]);

  const render = parseIcon(value);

  const containerStyle: React.CSSProperties = {
    width: size,
    height: size,
    fontSize: Math.round(size * 0.58),
  };

  const isImg =
    (render.kind === "file" || render.kind === "asset") && !imgError;
  const isFallback =
    render.kind === "fallback" ||
    ((render.kind === "file" || render.kind === "asset") && imgError);

  return (
    <div
      style={containerStyle}
      className={clsx(
        shape,
        "relative flex items-center justify-center overflow-hidden shrink-0 select-none",
        !isImg && "border border-df-subtle bg-df-subtle",
        missing && "opacity-65 grayscale-[35%]",
        className
      )}
    >
      {render.kind === "emoji" && (
        <span className="leading-none">{render.emoji}</span>
      )}

      {render.kind === "icon" && (
        <render.option.Component
          size={Math.max(12, Math.round(size * 0.56))}
          className={render.option.tint}
          strokeWidth={1.75}
        />
      )}

      {isImg && (
        <img
          src={render.src}
          alt=""
          className="w-full h-full object-contain pointer-events-none rounded-[inherit]"
          draggable={false}
          onError={() => setImgError(true)}
        />
      )}

      {isFallback && (
        <AppWindow
          size={Math.max(12, Math.round(size * 0.55))}
          className="text-df-secondary"
          strokeWidth={1.75}
        />
      )}

      {missing && size >= 20 && (
        <div
          className="absolute -top-0.5 -right-0.5 w-3.5 h-3.5 rounded-full bg-amber-500 text-black flex items-center justify-center shadow-sm"
          title="Target file is missing or moved"
        >
          <AlertTriangle size={9} strokeWidth={2.5} />
        </div>
      )}
    </div>
  );
});

export default AppIcon;

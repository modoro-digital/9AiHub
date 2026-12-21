import { useEffect, useRef, type ClipboardEvent } from "react";
import { ArrowUp, ImagePlus, Square, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { Tip } from "./Message";

const MAX_EDGE = 1600;
const MAX_IMAGES = 6;

/** Read an image file as a data URI, downscaling large ones so requests stay small. */
export async function imageToDataUrl(file: File): Promise<string> {
  const raw = await new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
  try {
    const bmp = await createImageBitmap(file);
    const scale = Math.min(1, MAX_EDGE / Math.max(bmp.width, bmp.height));
    if (scale === 1 && file.size < 1_500_000) return raw;
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(bmp.width * scale);
    canvas.height = Math.round(bmp.height * scale);
    canvas.getContext("2d")?.drawImage(bmp, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL(file.type === "image/png" ? "image/png" : "image/jpeg", 0.88);
  } catch {
    return raw;
  }
}

export const imageFiles = (files: FileList | File[] | null | undefined) =>
  Array.from(files ?? []).filter((f) => f.type.startsWith("image/"));

export function Composer({
  value,
  onChange,
  images,
  onImages,
  onSend,
  onStop,
  streaming,
  disabled,
  disabledReason,
  vision,
  visionReason,
  placeholder,
  focusKey,
}: {
  value: string;
  onChange: (v: string) => void;
  images: string[];
  onImages: (xs: string[]) => void;
  onSend: () => void;
  onStop: () => void;
  streaming: boolean;
  disabled?: boolean;
  disabledReason?: string;
  vision: boolean;
  visionReason: string;
  placeholder: string;
  /** Changing this refocuses the textarea. */
  focusKey?: string;
}) {
  const ta = useRef<HTMLTextAreaElement>(null);
  const file = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const el = ta.current;
    if (!el) return;
    el.style.height = "0px";
    el.style.height = `${Math.min(240, el.scrollHeight)}px`;
  }, [value]);
  useEffect(() => {
    ta.current?.focus();
  }, [focusKey]);

  const add = async (files: File[]) => {
    if (!vision || !files.length) return;
    const urls = await Promise.all(files.slice(0, MAX_IMAGES - images.length).map(imageToDataUrl));
    onImages([...images, ...urls]);
  };
  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const fs = imageFiles(e.clipboardData.files);
    if (fs.length && vision) {
      e.preventDefault();
      void add(fs);
    }
  };

  const canSend = !disabled && !streaming && (value.trim().length > 0 || images.length > 0);
  const attachBtn = (
    <button
      type="button"
      disabled={!vision || images.length >= MAX_IMAGES || disabled}
      onClick={() => file.current?.click()}
      aria-label={vision ? "Attach images" : visionReason}
      className="grid size-8 place-items-center rounded-lg text-faint transition-colors hover:bg-surface-2 hover:text-fg disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent"
    >
      <ImagePlus className="size-4" />
    </button>
  );

  return (
    <div
      className={cn(
        "rounded-[20px] border border-line bg-surface shadow-[0_1px_2px_rgb(0_0_0/0.04),0_12px_32px_-16px_rgb(0_0_0/0.18)] transition-[border,box-shadow] focus-within:border-line-strong dark:shadow-[0_12px_40px_-18px_rgb(0_0_0/0.7)]",
        "focus-within:shadow-[0_0_0_4px_var(--c-accent-soft),0_12px_32px_-16px_rgb(0_0_0/0.18)]",
      )}
    >
      {images.length > 0 && (
        <div className="flex flex-wrap gap-2 px-3 pt-3">
          {images.map((src, i) => (
            <div key={i} className="group/img relative">
              <img src={src} alt={`Attachment ${i + 1}`} className="size-16 rounded-xl border border-line object-cover" />
              <button
                type="button"
                aria-label={`Remove attachment ${i + 1}`}
                onClick={() => onImages(images.filter((_, j) => j !== i))}
                className="absolute -top-1.5 -right-1.5 grid size-5 place-items-center rounded-full border border-line bg-elevated text-muted opacity-0 shadow transition-opacity group-hover/img:opacity-100 hover:text-fg focus-visible:opacity-100"
              >
                <X className="size-3" />
              </button>
            </div>
          ))}
        </div>
      )}
      <textarea
        ref={ta}
        value={value}
        rows={1}
        disabled={disabled}
        placeholder={disabled ? disabledReason : placeholder}
        aria-label="Message"
        onChange={(e) => onChange(e.target.value)}
        onPaste={onPaste}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            if (canSend) onSend();
          }
        }}
        className="block max-h-[240px] min-h-[52px] w-full resize-none bg-transparent px-4 pt-3.5 pb-1 text-[14px] leading-relaxed text-fg outline-none placeholder:text-faint focus-visible:outline-none disabled:cursor-not-allowed"
      />
      <div className="flex items-center gap-1 px-2 pb-2">
        {vision ? attachBtn : <Tip tip={visionReason}>{attachBtn}</Tip>}
        <input
          ref={file}
          type="file"
          accept="image/*"
          multiple
          hidden
          onChange={(e) => {
            void add(imageFiles(e.target.files));
            e.target.value = "";
          }}
        />
        <span className="ml-1 hidden text-[11px] text-faint sm:inline">
          <span className="text-muted">Enter</span> to send · <span className="text-muted">Shift+Enter</span> new line
          {streaming && (
            <>
              {" "}
              · <span className="text-muted">Esc</span> to stop
            </>
          )}
        </span>
        <div className="ml-auto">
          {streaming ? (
            <button
              type="button"
              onClick={onStop}
              aria-label="Stop generating"
              title="Stop (Esc)"
              className="grid size-8 place-items-center rounded-full bg-fg text-bg transition-transform hover:scale-105 active:scale-95"
            >
              <Square className="size-3 fill-current" />
            </button>
          ) : (
            <button
              type="button"
              onClick={onSend}
              disabled={!canSend}
              aria-label="Send message"
              title="Send (Enter)"
              className="grid size-8 place-items-center rounded-full bg-accent text-accent-fg shadow-[0_1px_0_rgb(255_255_255/0.25)_inset,0_2px_8px_-2px_rgb(109_85_240/0.6)] transition-[transform,opacity] hover:scale-105 active:scale-95 disabled:scale-100 disabled:opacity-35 disabled:shadow-none"
            >
              <ArrowUp className="size-4" strokeWidth={2.4} />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

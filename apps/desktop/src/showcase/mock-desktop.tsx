import { Crop, FileImage, FileSpreadsheet, FileText, Folder, Hand, Home, Image, MousePointer2, RotateCw, Type, Download, Minus, Square, X } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "../lib/utils";
import type { FileItem } from "../mock/data";
import { useFreefall } from "../store/freefall";

/**
 * A fake "third-party" desktop used only by the showcase so the overlay,
 * ghost cursor and Guide annotations have real DOM targets (`data-ff-target`).
 */
export function MockDesktop() {
  const scene = useFreefall((s) => s.scene);
  return (
    <div className="absolute inset-0 overflow-hidden ff-wallpaper" aria-hidden>
      <div className="absolute inset-0 flex items-center justify-center p-10 pt-16">
        {scene === "files" ? <FilesWindow /> : <PhotosWindow />}
      </div>
      <Taskbar />
    </div>
  );
}

function Taskbar() {
  return (
    <div className="absolute inset-x-0 bottom-0 flex h-9 items-center justify-center gap-1 border-t border-line bg-surface/60 backdrop-blur">
      {[Home, Folder, Image, FileText].map((Icon, i) => (
        <span key={i} className="flex h-7 w-7 items-center justify-center rounded-md text-fg-subtle">
          <Icon className="h-4 w-4" />
        </span>
      ))}
    </div>
  );
}

function AppWindow({ title, children, className }: { title: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn("flex w-full max-w-[880px] flex-col overflow-hidden rounded-xl border border-line bg-surface shadow-window", className)}>
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-line px-3">
        <span className="text-xs font-medium text-fg-muted">{title}</span>
        <span className="flex items-center gap-3 text-fg-subtle">
          <Minus className="h-3.5 w-3.5" />
          <Square className="h-3 w-3" />
          <X className="h-3.5 w-3.5" />
        </span>
      </div>
      {children}
    </div>
  );
}

const kindIcon: Record<FileItem["kind"], typeof Folder> = {
  folder: Folder,
  pdf: FileText,
  doc: FileText,
  image: FileImage,
  sheet: FileSpreadsheet
};

function FilesWindow() {
  const files = useFreefall((s) => s.files);
  return (
    <AppWindow title="Files — ~/Documents" className="h-[min(480px,100%)]">
      <div className="flex min-h-0 flex-1">
        <nav className="w-44 shrink-0 space-y-0.5 border-r border-line bg-sunken/40 p-2 text-xs text-fg-muted">
          {[
            [Home, "Home"],
            [FileText, "Documents"],
            [Download, "Downloads"],
            [Image, "Pictures"]
          ].map(([Icon, label]) => {
            const I = Icon as typeof Home;
            return (
              <div
                key={label as string}
                className={cn(
                  "flex h-7 items-center gap-2 rounded-md px-2",
                  label === "Documents" && "bg-fg/[0.06] text-fg"
                )}
              >
                <I className="h-3.5 w-3.5" />
                {label as string}
              </div>
            );
          })}
        </nav>
        <div className="min-w-0 flex-1 p-2">
          <div className="grid grid-cols-[1fr_90px_120px] px-3 py-1.5 text-2xs font-medium uppercase tracking-wider text-fg-subtle">
            <span>Name</span>
            <span>Size</span>
            <span>Modified</span>
          </div>
          {files.items.map((f) => {
            const Icon = kindIcon[f.kind];
            const selected = files.selected === f.id;
            const renaming = files.renaming === f.id;
            return (
              <div
                key={f.id}
                data-ff-target={`file-${f.id}`}
                className={cn(
                  "grid h-9 grid-cols-[1fr_90px_120px] items-center rounded-md px-3 text-[13px] transition-colors",
                  selected ? "bg-accent/15 text-fg" : "text-fg-muted"
                )}
              >
                <span className="flex min-w-0 items-center gap-2.5">
                  <Icon className={cn("h-4 w-4 shrink-0", f.kind === "folder" ? "text-accent-ink/80" : "text-fg-subtle")} />
                  {renaming ? (
                    <span
                      data-ff-target={`file-${f.id}-name`}
                      className="rounded border border-accent/70 bg-surface px-1.5 py-0.5 font-medium text-fg"
                    >
                      {files.renameText}
                      <span className="ml-px inline-block h-3.5 w-px translate-y-0.5 animate-pulse bg-fg" />
                    </span>
                  ) : (
                    <span data-ff-target={`file-${f.id}-name`} className={cn("truncate", selected && "font-medium")}>
                      {f.name}
                    </span>
                  )}
                </span>
                <span className="ff-num text-xs text-fg-subtle">{f.size}</span>
                <span className="text-xs text-fg-subtle">{f.modified}</span>
              </div>
            );
          })}
        </div>
      </div>
    </AppWindow>
  );
}

function PhotosWindow() {
  const tools = [
    { id: "tool-move", icon: Hand, label: "Move" },
    { id: "tool-select", icon: MousePointer2, label: "Select" },
    { id: "tool-crop", icon: Crop, label: "Crop" },
    { id: "tool-rotate", icon: RotateCw, label: "Rotate" },
    { id: "tool-text", icon: Type, label: "Text" }
  ];
  return (
    <AppWindow title="Photo Editor — IMG_2048.jpg" className="h-[min(500px,100%)]">
      <div className="flex min-h-0 flex-1">
        <div className="flex w-14 shrink-0 flex-col items-center gap-1 border-r border-line bg-sunken/40 py-2">
          {tools.map((t) => (
            <span
              key={t.id}
              data-ff-target={t.id}
              className="flex h-10 w-10 flex-col items-center justify-center gap-0.5 rounded-md text-fg-muted"
            >
              <t.icon className="h-4 w-4" />
              <span className="text-[9px]">{t.label}</span>
            </span>
          ))}
        </div>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="relative flex flex-1 items-center justify-center bg-sunken/60 p-6">
            <div
              data-ff-target="photo-canvas"
              className="relative aspect-[3/2] h-full max-h-[300px] overflow-hidden rounded-sm"
              style={{
                background:
                  "linear-gradient(180deg, #8fb8cf 0%, #c9dbe3 45%, #6f8a76 46%, #4d6a57 70%, #3a4f42 100%)"
              }}
            >
              <div
                className="absolute bottom-[54%] left-[8%] h-[38%] w-[46%]"
                style={{ background: "#5f7380", clipPath: "polygon(0 100%, 45% 0, 100% 100%)" }}
              />
              <div
                className="absolute bottom-[54%] left-[38%] h-[30%] w-[52%]"
                style={{ background: "#738896", clipPath: "polygon(0 100%, 55% 0, 100% 100%)" }}
              />
              <div className="absolute inset-[10%] border border-white/90 shadow-[0_0_0_9999px_rgba(0,0,0,0.35)]">
                {["-left-1 -top-1", "-right-1 -top-1", "-left-1 -bottom-1"].map((pos) => (
                  <span key={pos} className={cn("absolute h-2.5 w-2.5 bg-white", pos)} />
                ))}
                <span data-ff-target="photo-handle" className="absolute -bottom-1 -right-1 h-2.5 w-2.5 bg-white" />
              </div>
            </div>
          </div>
          <div className="flex h-11 items-center justify-end gap-2 border-t border-line px-3">
            <span className="rounded-md border border-line px-3 py-1 text-xs text-fg-muted">Cancel</span>
            <span data-ff-target="btn-apply" className="rounded-md bg-fg px-3 py-1 text-xs font-medium text-bg">
              Apply
            </span>
          </div>
        </div>
      </div>
    </AppWindow>
  );
}

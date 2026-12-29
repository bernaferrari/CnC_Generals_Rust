import { ArrowUpRight, Download, Play } from "lucide-react"
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog"
import type { Replay } from "@/model"
type Name = Replay["name"]
const titles = {
  intersection: "Intersection",
  hybrid: "Parking · Hybrid",
  starter: "Parking · Starter",
  screen: "Moving screen",
  scatter: "Scatter & regroup",
  crossfire: "Crossfire",
  airdrop: "Supply drop",
  artillery: "Artillery escape",
  transport: "Transport pickup",
} satisfies Record<Name, string>
const colors = ["#ff885a", "#55baff", "#85e1bf", "#e4b0ff"]

function Preview({ replay }: { replay: Replay }) {
  const { width, height, walls, danger, pickup, facility, tracks } = replay
  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      aria-hidden="true"
      className="h-full w-full"
      preserveAspectRatio={width / height < 1.15 ? "xMidYMid meet" : "xMidYMid slice"}
    >
      <path d={walls} fill="#454e5b" />
      <path d={danger} fill="#a93f28" opacity=".59" />
      {facility && (
        <g strokeWidth={4}>
          <line
            x1={facility.entry[0]}
            y1={facility.entry[1]}
            x2={facility.exit[0]}
            y2={facility.exit[1]}
            stroke="#b9c3cf"
            strokeDasharray="9 14"
            opacity=".62"
          />
          {([facility.entry, facility.exit] as const).map(([x, y], index) => (
            <circle
              key={index}
              cx={x}
              cy={y}
              r={facility.radius}
              fillOpacity=".18"
              stroke="currentColor"
              fill="currentColor"
              color={index === 0 ? "#ffc26b" : "#85e1bf"}
            />
          ))}
        </g>
      )}
      {pickup && (
        <circle
          cx={pickup[0]}
          cy={pickup[1]}
          r={pickup[2]}
          fill="#ffae3028"
          stroke="#ffbc64"
          strokeWidth={4}
          strokeDasharray="13 12"
        />
      )}
      {tracks.map((t, i) => (
        <g key={i} color={colors[t.group % colors.length]}>
          <polyline
            points={t.points}
            stroke="currentColor"
            strokeOpacity={0.56}
            strokeWidth={3}
            fill="none"
          />
          <rect
            x={-t.width / 2}
            y={-t.height / 2}
            width={t.width}
            height={t.height}
            rx={4}
            fill="currentColor"
            transform={`translate(${t.x} ${t.y})rotate(${t.angle})`}
          />
        </g>
      ))}
    </svg>
  )
}

export function Gallery({ replays, select }: { replays: Replay[]; select: (id: Name) => void }) {
  return (
    <section className="py-12 lg:py-16" aria-labelledby="gallery-title" id="replays">
      <h2 id="gallery-title" className="section-title">
        Replay lab
      </h2>
      <p className="text-muted-foreground mt-2.5 max-w-2xl text-[15px] leading-6">
        Track a squad escaping artillery fire, watch a transport fill up, or compare two parking
        runs.
      </p>
      <div className="mt-7 grid gap-5 sm:grid-cols-2 lg:grid-cols-3">
        {replays.map((replay) => (
          <button
            key={replay.name}
            onClick={() => select(replay.name)}
            className="group overflow-hidden rounded-xl border bg-[#14171c] text-left transition-colors hover:border-white/40"
          >
            <div className="relative aspect-[2/1] overflow-hidden border-b bg-[#1c222a] bg-[radial-gradient(#343d49_0.8px,transparent_1px)] bg-size-[15px_15px]">
              <Preview replay={replay} />
              <div className="group-hover:border-primary group-hover:bg-primary group-focus-visible:bg-primary absolute right-4 bottom-4 grid size-11 place-items-center rounded-full border border-white/20 bg-black/65 text-white transition-colors group-hover:text-black group-focus-visible:text-black">
                <Play fill="currentColor" className="ml-0.5 size-4" />
              </div>
            </div>
            <div className="flex items-center justify-between gap-2 px-4 py-4 sm:px-5">
              <span className="font-semibold tracking-tight">{titles[replay.name]}</span>
              <span className="text-muted-foreground font-mono text-xs max-[390px]:text-[10px]">
                {replay.count} units · {replay.seconds}s
              </span>
            </div>
          </button>
        ))}
      </div>
      <div className="text-muted-foreground mt-5 flex flex-wrap items-center justify-between gap-4 text-sm">
        <p>
          Download both parking runs. Open one, choose{" "}
          <strong className="text-foreground font-medium">Compare replay</strong>, then select the
          other.
        </p>
        <div className="flex gap-6">
          {(["starter", "hybrid"] as const).map((id) => (
            <a
              key={id}
              className="inline-flex min-h-11 items-center gap-2 hover:text-white"
              download
              href={id + ".replay.html"}
            >
              <Download className="size-4" />
              {titles[id]}
            </a>
          ))}
        </div>
      </div>
    </section>
  )
}
export function ReplayDialog({
  selected,
  onClose,
  restoreFocus,
}: {
  selected: Name | null
  onClose: () => void
  restoreFocus: () => void
}) {
  const url = selected + ".replay.html"
  return (
    <Dialog
      open={!!selected}
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      {selected && (
        <DialogContent
          finalFocus={() => {
            restoreFocus()
            return false
          }}
          className="bg-background flex h-[92dvh] w-[96vw] max-w-[96vw] flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[1440px]"
        >
          <div className="flex min-h-14 items-center justify-between gap-2 border-b pr-14 pl-5">
            <DialogTitle className="text-base">{titles[selected]}</DialogTitle>
            <DialogDescription className="sr-only">
              Recorded simulation. Use the playback controls or choose a bookmark.
            </DialogDescription>
            <a
              href={url}
              className="text-muted-foreground inline-flex items-center gap-1 text-sm whitespace-nowrap hover:text-white"
            >
              Full page
              <ArrowUpRight className="size-4" />
            </a>
          </div>
          <iframe
            className="min-h-0 w-full flex-1"
            title={titles[selected] + " interactive replay"}
            src={url + "?play=1"}
          />
        </DialogContent>
      )}
    </Dialog>
  )
}

import { ArrowUpRight, Play } from "lucide-react"
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog"
import { useEffect, useRef, useState } from "react"
import { ShareButton } from "./ShareButton"
import { Select, SelectContent, SelectTrigger, SelectItem, SelectValue } from "./ui/select"
import { courses } from "@/live/courses"
import { planners } from "@/planners"
import { colors } from "@/live/board"
import type { Planner, Replay } from "@/model"
type Name = Replay["name"]
const titles: Partial<Record<Name, string>> = {
  intersection: "Intersection",
  hybrid: "Parking · Hybrid",
  starter: "Parking · Starter",
  screen: "Moving screen",
  scatter: "Scatter & regroup",
  crossfire: "Crossfire",
  airdrop: "Supply drop",
  artillery: "Artillery escape",
  transport: "Transport pickup",
}
function title(replay: Replay) {
  return titles[replay.name] ?? planners[replay.planner].title
}
function courseName(id: string) {
  return courses.find((course) => course.id === id)?.name ?? "Parking"
}
function collection(replay: Replay) {
  return titles[replay.name] ? "highlights" : replay.course
}

function Preview({ replay }: { replay: Replay }) {
  const { width, height, walls, danger, pickup, facility, tracks } = replay
  return (
    <svg
      viewBox={`-10 -10 ${width + 20} ${height + 20}`}
      aria-hidden="true"
      className="h-full w-full"
      preserveAspectRatio="xMidYMid meet"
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
          <g
            transform={`translate(${t.x} ${t.y})rotate(${t.angle})scale(${t.width / 24} ${t.height / 16})`}
          >
            {t.kind === "Infantry" ? (
              <circle r="8" fill="currentColor" />
            ) : (
              <>
                <rect x="-12" y="-8" width="24" height="16" rx="2" fill="currentColor" />
                {t.kind === "Car" ? (
                  <path fill="#111c26aa" d="M-9 -6h3v12h-3zM0 -6h5v12H0z" />
                ) : (
                  <>
                    <path fill="#111c26aa" d="M-12 -7h24v2h-24zM-12 5h24v2h-24zM-6 -4h11v8h-11z" />
                    <path stroke="#ffe6c5" strokeWidth="2.5" d="M0 0h15" />
                  </>
                )}
              </>
            )}
          </g>
        </g>
      ))}
    </svg>
  )
}

export function Gallery({
  replays,
  select,
  category,
  filter,
}: {
  replays: Replay[]
  select: (id: Name) => void
  category: string
  filter: (category: string) => void
}) {
  const sets = [...new Set(replays.map(collection))]
  const highlights = category === "highlights"
  const items = replays.filter((r) => collection(r) === category)
  const label = (id: string) => (id === "highlights" ? "Highlights" : "Armor · " + courseName(id))
  return (
    <section className="py-12 lg:py-16" aria-labelledby="gallery-title" id="replays">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <h2 id="gallery-title" className="section-title">
          Replay lab
        </h2>
        {sets.length > 1 && (
          <div className="flex w-full items-center gap-3 sm:w-72">
            <span className="label">Series</span>
            <Select value={category} onValueChange={(v) => v && filter(v)}>
              <SelectTrigger aria-label="Replay series">
                <SelectValue>{label(category)}</SelectValue>
              </SelectTrigger>
              <SelectContent>
                {sets.map((id) => (
                  <SelectItem key={id} value={id} label={label(id)}>
                    {label(id)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        )}
      </div>
      <p className="text-muted-foreground mt-2.5 max-w-2xl text-[15px] leading-6">
        {highlights
          ? "Watch a squad escape artillery fire or open either parking run to compare planners."
          : "Open a run to compare two planners with the same seed and starting positions."}
      </p>
      <div
        className={
          "mt-7 grid gap-5 sm:grid-cols-2 " + (highlights ? "lg:grid-cols-3" : "xl:grid-cols-4")
        }
      >
        {items.map((replay) => (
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
              <span className="font-semibold tracking-tight">{title(replay)}</span>
              <span className="text-muted-foreground font-mono text-xs max-[390px]:text-[10px]">
                {highlights
                  ? replay.count + " units · " + replay.seconds + "s"
                  : replay.settled + "/" + replay.count + " settled"}
              </span>
            </div>
          </button>
        ))}
      </div>
    </section>
  )
}
export type Selection = { replay: Replay; vs?: Planner }
export function ReplayDialog({
  selected,
  replays,
  onClose,
  restoreFocus,
  change,
}: {
  selected: Selection | null
  replays: Replay[]
  onClose: () => void
  restoreFocus: () => void
  change: (selection: Selection) => void
}) {
  const frame = useRef<HTMLIFrameElement>(null)
  useEffect(() => {
    function receive(e: MessageEvent) {
      if (frame.current && e.source === frame.current.contentWindow && e.data === "traffic:close")
        onClose()
    }
    window.addEventListener("message", receive)
    return () => window.removeEventListener("message", receive)
  }, [onClose])
  const replay = selected?.replay
  const vs = selected?.vs
  const alternatives = replays.filter((r) => r.course === replay?.course && r.name !== replay?.name)
  const url =
    replay && vs
      ? replay.course + ".match.html?planner=" + replay.planner + "&vs=" + vs
      : replay?.name + ".replay.html"
  return (
    <Dialog
      open={!!selected}
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      {replay && (
        <DialogContent
          finalFocus={() => {
            restoreFocus()
            return false
          }}
          className="bg-background flex h-[94dvh] w-[96vw] max-w-[96vw] flex-col gap-0 overflow-hidden rounded-xl p-0 max-sm:h-dvh max-sm:w-screen max-sm:max-w-none max-sm:rounded-none sm:max-w-[1440px]"
        >
          <div className="flex min-h-14 flex-wrap items-center gap-1 border-b py-1.5 pr-14 pl-3 sm:gap-3 sm:pl-5">
            <DialogTitle className="mr-auto text-sm sm:text-base">
              {collection(replay) === "highlights"
                ? title(replay)
                : courseName(replay.course) + " · " + title(replay)}
            </DialogTitle>
            <DialogDescription className="sr-only">
              Recorded simulation. Use the playback controls or choose a bookmark.
            </DialogDescription>
            {alternatives.length > 0 && (
              <div className="w-44 max-sm:order-last max-sm:w-full">
                <Select
                  value={vs ?? "solo"}
                  onValueChange={(v) => {
                    if (v) change({ replay, vs: v === "solo" ? undefined : (v as Planner) })
                  }}
                >
                  <SelectTrigger aria-label="Compare against">
                    <SelectValue>{vs ? "vs. " + planners[vs].title : "Compare with…"}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="solo" label="Single run">
                      Single run
                    </SelectItem>
                    {alternatives.map((r) => (
                      <SelectItem key={r.name} value={r.planner} label={planners[r.planner].title}>
                        {planners[r.planner].title}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            )}
            <ShareButton
              section="replays"
              params={{ replay: replay.name, ...(vs ? { vs } : {}) }}
            />
            <a
              href={url}
              aria-label="Full page"
              className="text-muted-foreground inline-flex min-h-11 min-w-11 items-center justify-center gap-1 text-sm whitespace-nowrap hover:text-white"
            >
              <span className="max-sm:hidden">Full page</span>
              <ArrowUpRight className="size-4" />
            </a>
          </div>
          <iframe
            ref={frame}
            className="min-h-0 w-full flex-1"
            title={title(replay) + " interactive replay"}
            src={url + (vs ? "&" : "?") + "play=1"}
          />
        </DialogContent>
      )}
    </Dialog>
  )
}

export function useReplays(replays: Replay[]) {
  const [selected, change] = useState<Selection | null>(null)
  const [category, filter] = useState("highlights")
  const opener = useRef<HTMLElement | null>(null)
  useEffect(() => {
    const params = new URLSearchParams(location.search)
    const replay = replays.find((r) => r.name === params.get("replay"))
    if (!replay || location.hash !== "#replays") return
    const rival = replays.find(
      (r) => r.course === replay.course && r !== replay && r.planner === params.get("vs"),
    )
    filter(collection(replay))
    change({ replay, vs: rival?.planner })
  }, [replays])
  function select(name: Name) {
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
    change({ replay: replays.find((r) => r.name === name)! })
  }
  function close() {
    change(null)
    if (location.protocol !== "file:" && new URLSearchParams(location.search).has("replay"))
      history.replaceState(null, "", location.pathname + "#replays")
  }
  return {
    gallery: { replays, category, filter, select },
    dialog: {
      replays,
      selected,
      change,
      onClose: close,
      restoreFocus: () => opener.current?.focus(),
    },
  }
}

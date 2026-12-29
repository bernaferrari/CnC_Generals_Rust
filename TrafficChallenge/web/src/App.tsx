import { TooltipProvider } from "./components/ui/tooltip"
import { Download, Play, Timer, Route, Box, Activity } from "lucide-react"
import { useState, useRef } from "react"
import type { Release, Replay } from "./model"
import { Brand, Header } from "./components/Header"
import { Playground } from "./live/Playground"
import { Leaderboard } from "./components/Leaderboard"
import { Quickstart } from "./components/Quickstart"
import { Gallery, ReplayDialog } from "./components/Replays"
import { ButtonLink } from "./components/ui/button"

function Metrics({ release }: { release: Release }) {
  const population = Math.max(
    ...release.suites.scaling.rows.flatMap((row) => row.scaling.map((point) => point.units)),
  )
  const stats = [
    { icon: Route, value: release.suites.reference.courses, label: "Standard courses" },
    { icon: Box, value: population.toLocaleString("en-US"), label: "Units at scale" },
    { icon: Activity, value: "30", unit: "Hz", label: "Simulation rate" },
    { icon: Timer, value: "33.33", unit: "ms", label: "Tick budget" },
  ]
  return (
    <section aria-label="Benchmark specifications" className="border-y bg-[#111419]">
      <dl className="wrap-site grid grid-cols-2 gap-y-7 py-7 md:grid-cols-4 md:py-8">
        {stats.map(({ icon: Icon, value, unit, label }) => (
          <div
            key={label}
            className="flex items-center gap-3 border-white/12 even:border-l even:pl-4 max-[360px]:gap-2 max-[360px]:even:pl-2 md:not-first:border-l md:not-first:pl-4 lg:gap-4 lg:not-first:pl-[4vw] xl:gap-5"
          >
            <Icon
              aria-hidden="true"
              strokeWidth={1.7}
              className="text-primary size-6 shrink-0 lg:size-8"
            />
            <div className="flex flex-col-reverse gap-1">
              <dt className="text-muted-foreground text-xs leading-4 lg:text-sm">{label}</dt>
              <dd className="text-[24px] leading-none font-semibold tracking-[-0.045em] max-[360px]:text-xl lg:text-[30px]">
                {value}
                {unit && (
                  <span className="ml-1.5 text-[.72em] font-medium tracking-tight">{unit}</span>
                )}
              </dd>
            </div>
          </div>
        ))}
      </dl>
    </section>
  )
}

export function App({ release }: { release: Release }) {
  const [selected, setSelected] = useState<Replay["name"] | null>(null)
  const opener = useRef<HTMLElement | null>(null)
  function select(name: Replay["name"]) {
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
    setSelected(name)
  }
  return (
    <TooltipProvider delay={360}>
      <div id="overview">
        <a
          href="#leaderboard"
          className="sr-only z-20 bg-white p-4 text-black focus:not-sr-only focus:absolute"
        >
          Skip to results
        </a>
        <Header version={release.version} />
        <main>
          <section
            className="relative isolate overflow-hidden bg-[#0b0d10]"
            aria-labelledby="headline"
          >
            <img
              className="hero-art pointer-events-none -z-20 select-none"
              fetchPriority="high"
              src="./intersection.webp"
              width="2160"
              height="1300"
              alt="Illustration of orange tanks and blue vehicles taking crossing routes through a city intersection."
            />
            <div className="pointer-events-none absolute inset-0 -z-10 bg-[linear-gradient(0deg,#0b0d1060,transparent_22%,transparent_74%,#0b0d1030)] md:bg-[linear-gradient(90deg,#0b0d10_6%,#0b0d10da_31%,#0b0d1005_63%),linear-gradient(0deg,#0b0d1066,transparent_22%,transparent_75%,#0b0d1033)]" />
            <div className="wrap-site pt-12 pb-[min(67vw,355px)] md:py-[clamp(3.6rem,5.2vw,5.7rem)]">
              <div className="text-primary flex items-center gap-3 font-mono text-[11px] font-medium tracking-[.13em] uppercase sm:text-xs">
                <span className="bg-primary h-0.5 w-7" /> RTS pathfinding benchmark
              </div>
              <h1
                id="headline"
                className="font-display mt-5 -ml-[.025em] text-[clamp(2.4rem,13.4vw,5.45rem)] leading-[.95] font-bold tracking-[-.025em] uppercase italic md:text-[clamp(3.6rem,6.65vw,6.65rem)]"
              >
                Move every unit.
                <br />
                <span className="text-primary">Beat the clock.</span>
              </h1>
              <p className="mt-5 max-w-[28em] text-base leading-relaxed tracking-[-.012em] text-[#b8bec8] md:max-w-[min(40vw,28em)] lg:mt-6 lg:text-lg">
                Build a real-time planner for tanks, cars, and infantry. Route them through crowded
                roads and changing orders, all within 33 milliseconds per tick.
              </p>
              <div className="mt-7 flex flex-wrap gap-3 lg:mt-8 max-[350px]:[&>*]:px-3!">
                <ButtonLink
                  size="lg"
                  className="h-12 gap-2.5 font-semibold hover:bg-[#ff895b] sm:px-5 sm:text-[15px]"

                  href={release.archive}
                  download
                >
                  <Download className="size-[18px]" strokeWidth="2.4" />
                  Download<span className="-ml-1.5 max-[490px]:hidden"> benchmark</span>
                </ButtonLink>
                <ButtonLink
                  size="lg"
                  variant="outline"
                  className="h-12 border-white/20 bg-[#171a1e]/90 font-semibold sm:px-5 sm:text-[15px]"

                  href="#playground"
                >
                  <Play className="size-[16px]" fill="currentColor" />
                  Try live demo
                </ButtonLink>
              </div>
            </div>
          </section>
          <Metrics release={release} />
          <div className="wrap-site divide-y">
            <Playground />
            <Leaderboard suites={release.suites} />
            <Gallery replays={release.replays} select={select} />
            <Quickstart release={release} />
          </div>
        </main>
        <footer className="border-t pb-[env(safe-area-inset-bottom)]">
          <div className="wrap-site flex flex-wrap items-center justify-between gap-6 py-8">
            <Brand />
            <div className="text-muted-foreground flex gap-5 text-sm">
              <a className="hover:text-white" href="./licenses.txt">
                Licenses
              </a>
              <a className="hover:text-white" href="#overview">
                Back to top ↑
              </a>
            </div>
          </div>
        </footer>
        <ReplayDialog
          selected={selected}
          onClose={() => setSelected(null)}
          restoreFocus={() => opener.current?.focus()}
        />
      </div>
    </TooltipProvider>
  )
}

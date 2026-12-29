import { Menu, X, ArrowUpRight } from "lucide-react"
import { useState, useEffect } from "react"
import { Button } from "./ui/button"
import { cn } from "@/lib/utils"

const sections = ["Overview", "Playground", "Leaderboard", "Replays", "Quickstart"]
const repository = "https://github.com/bernaferrari/CnC_Generals_Rust/tree/main/TrafficChallenge"

export function Brand() {
  return (
    <a
      href="#overview"
      className="inline-flex items-center gap-2.5 text-[19px] leading-none font-bold tracking-[-.05em] whitespace-nowrap max-[365px]:text-[16px]"
    >
      <img src="./mark.svg" className="w-9" width="36" height="27" alt="" />
      Traffic Challenge
    </a>
  )
}

export function Header({ version }: { version: string }) {
  const [opened, setOpened] = useState(false)
  const [active, setActive] = useState("overview")
  useEffect(() => {
    function update() {
      if (window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 2) {
        setActive("quickstart")
        return
      }
      const current = sections.filter(
        (item) =>
          (document.getElementById(item.toLowerCase())?.getBoundingClientRect().top ?? Infinity) <
          120,
      )
      setActive(current.at(-1)?.toLowerCase() ?? "overview")
    }
    update()
    window.addEventListener("scroll", update, { passive: true })
    return () => window.removeEventListener("scroll", update)
  }, [])
  return (
    <header
      className="sticky top-0 z-10 border-b bg-[#0b0d10]"
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setOpened(false)
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape" && opened) {
          setOpened(false)
          e.currentTarget.querySelector<HTMLButtonElement>("[aria-controls=main-nav]")?.focus()
        }
      }}
    >
      <div className="wrap-site flex h-[68px] items-center justify-between gap-4 md:h-[76px]">
        <div className="flex items-center gap-3" onClick={() => setOpened(false)}>
          <Brand />
          <span className="rounded border border-white/15 bg-white/5 px-1.5 py-0.5 font-mono text-[11px] text-[#bdc3cd] max-[410px]:hidden">
            v{version}
          </span>
        </div>

        <div className="flex items-center gap-1 lg:order-2">
          <Button
            asChild
            variant="outline"
            className="h-10 border-white/15 bg-[#13161a] max-sm:size-10"
          >
            <a href={repository} aria-label="Source on GitHub">
              <svg
                className="size-[18px]"
                viewBox="0 0 24 24"
                fill="currentColor"
                aria-hidden="true"
              >
                <path d="M12 .5a12 12 0 0 0-3.8 23.38c.6.11.82-.26.82-.58v-2.2c-3.35.72-4.05-1.43-4.05-1.43-.54-1.4-1.34-1.76-1.34-1.76-1.09-.74.09-.73.09-.73 1.2.08 1.84 1.24 1.84 1.24 1.07 1.84 2.81 1.31 3.5 1 .1-.78.42-1.31.76-1.61-2.67-.3-5.47-1.34-5.47-5.94 0-1.31.47-2.39 1.24-3.23-.13-.3-.54-1.53.12-3.19 0 0 1.01-.32 3.3 1.23a11.4 11.4 0 0 1 6 0c2.3-1.55 3.3-1.23 3.3-1.23.66 1.66.25 2.89.13 3.19.77.84 1.23 1.92 1.23 3.23 0 4.61-2.81 5.63-5.48 5.93.43.37.82 1.11.82 2.23v3.27c0 .32.21.69.83.58A12 12 0 0 0 12 .5" />
              </svg>
              <span className="max-sm:hidden">GitHub</span>
              <ArrowUpRight className="text-muted-foreground max-sm:hidden" />
            </a>
          </Button>
          <Button
            variant="ghost"
            size="icon-lg"
            className="lg:hidden"
            aria-expanded={opened}
            aria-label={opened ? "Close navigation" : "Open navigation"}
            aria-controls="main-nav"
            onClick={() => setOpened(!opened)}
          >
            {opened ? <X className="size-5" /> : <Menu className="size-5" />}
          </Button>
        </div>
        <nav
          id="main-nav"
          aria-label="Main"
          className={cn(
            "text-sm font-medium lg:order-1 lg:flex lg:h-full lg:gap-8 xl:gap-10",
            opened
              ? "bg-background absolute inset-x-0 top-full grid gap-0 border-y px-5 py-3 shadow-xl lg:static lg:border-0 lg:p-0"
              : "hidden",
          )}
        >
          {sections.map((name) => {
            const id = name.toLowerCase()
            return (
              <a
                key={id}
                href={"#" + id}
                onClick={() => setOpened(false)}
                aria-current={active === id ? "location" : undefined}
                className="text-muted-foreground aria-[current=location]:text-primary lg:aria-[current=location]:border-primary flex min-h-11 items-center border-transparent transition-colors hover:text-white lg:border-b-2 lg:pt-0.5 lg:aria-[current=location]:text-white"
              >
                {name}
              </a>
            )
          })}
        </nav>
      </div>
    </header>
  )
}

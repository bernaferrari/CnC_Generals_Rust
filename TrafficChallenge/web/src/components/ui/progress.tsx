import { Progress as Primitive } from "@base-ui/react/progress"

export function Progress({ value, label }: { value: number; label: string }) {
  return (
    <Primitive.Root data-slot="progress" value={value} aria-label={label}>
      <Primitive.Track className="relative h-1 overflow-hidden bg-white/10">
        <Primitive.Indicator className="bg-primary h-full motion-safe:transition-[width] motion-safe:duration-200 motion-safe:ease-linear" />
      </Primitive.Track>
    </Primitive.Root>
  )
}

// Small styled primitives in the shadcn manner: plain elements with Tailwind classes, owned as source.
import type { ComponentProps, ReactNode } from 'react'
import { Icon } from './icons'

export const cx = (...classes: (string | false | null | undefined)[]) => classes.filter(Boolean).join(' ')

/** The ring every focusable control shows when reached by keyboard. */
export const FOCUS = 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand-500/40 focus-visible:ring-offset-1'

const BUTTON = {
  primary: 'bg-brand-600 text-white shadow-sm hover:bg-brand-700',
  secondary: 'border border-zinc-300 bg-white text-zinc-800 shadow-xs hover:border-zinc-400 hover:bg-zinc-50',
  ghost: 'text-zinc-700 hover:bg-zinc-100 hover:text-zinc-900',
  danger: 'bg-red-600 text-white shadow-sm hover:bg-red-700',
  /** Opens a destructive action's confirmation; the solid `danger` is for the confirming button itself. */
  dangerOutline: 'border border-red-200 bg-white text-red-600 shadow-xs hover:border-red-300 hover:bg-red-50',
}

const BUTTON_SIZE = { sm: 'h-7 px-2.5 text-xs', md: 'h-8 px-3 text-sm' }

export function Button({
  variant = 'primary',
  size = 'md',
  className,
  ...props
}: ComponentProps<'button'> & { variant?: keyof typeof BUTTON; size?: keyof typeof BUTTON_SIZE }) {
  return (
    <button
      type="button"
      className={cx(
        'inline-flex shrink-0 items-center justify-center gap-1.5 rounded-md font-medium whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-50',
        FOCUS,
        BUTTON_SIZE[size],
        BUTTON[variant],
        className,
      )}
      {...props}
    />
  )
}

const FIELD = cx(
  'h-8 rounded-md border border-zinc-300 bg-white px-2.5 text-sm shadow-xs transition-colors placeholder:text-zinc-400',
  'hover:border-zinc-400 focus:border-brand-500 focus:ring-2 focus:ring-brand-500/20 focus:outline-none',
  'disabled:cursor-not-allowed disabled:bg-zinc-50 disabled:text-zinc-500',
)

export const Input = ({ className, ...props }: ComponentProps<'input'>) => (
  <input className={cx(FIELD, className)} {...props} />
)

export const Textarea = ({ className, ...props }: ComponentProps<'textarea'>) => (
  <textarea className={cx(FIELD, 'h-auto min-h-24 w-full py-1.5 leading-relaxed', className)} {...props} />
)

export const Select = ({ className, ...props }: ComponentProps<'select'>) => (
  <select className={cx(FIELD, 'cursor-pointer pr-8', className)} {...props} />
)

/** A text box with a search icon and a button that clears it. */
export function SearchInput({ value, onValueChange, className, ...props }: Omit<ComponentProps<'input'>, 'value'> & {
  value: string
  onValueChange: (value: string) => void
}) {
  return (
    <div className={cx('relative', className)}>
      <Icon name="search" className="pointer-events-none absolute top-1/2 left-2.5 size-4 transform-[translateY(-50%)] text-zinc-400" />
      <Input
        type="search"
        value={value}
        onChange={(e) => onValueChange(e.target.value)}
        onKeyDown={(e) => {
          // Esc clears the box before it would close anything else.
          if (e.key === 'Escape' && value) {
            e.preventDefault()
            onValueChange('')
          }
        }}
        className="w-full pr-8 pl-8 [&::-webkit-search-cancel-button]:hidden"
        {...props}
      />
      {value && (
        <button
          type="button"
          aria-label="清除"
          onClick={() => onValueChange('')}
          className={cx('absolute top-1/2 right-1.5 grid size-5 transform-[translateY(-50%)] place-items-center rounded text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700', FOCUS)}
        >
          <Icon name="x" className="size-3.5" />
        </button>
      )}
    </div>
  )
}

const TONE = {
  gray: 'bg-zinc-100 text-zinc-700 ring-zinc-500/15',
  blue: 'bg-sky-50 text-sky-700 ring-sky-600/20',
  amber: 'bg-amber-50 text-amber-800 ring-amber-600/25',
  green: 'bg-emerald-50 text-emerald-700 ring-emerald-600/20',
  red: 'bg-red-50 text-red-700 ring-red-600/20',
}
export type Tone = keyof typeof TONE

export const Badge = ({ tone = 'gray', title, children }: { tone?: Tone; title?: string; children: ReactNode }) => (
  <span
    title={title}
    className={cx('inline-flex items-center rounded-md px-1.5 py-0.5 text-xs font-medium whitespace-nowrap ring-1 ring-inset', TONE[tone])}
  >
    {children}
  </span>
)

export const Empty = ({ children, action }: { children: ReactNode; action?: ReactNode }) => (
  <div className="flex flex-col items-center gap-3 rounded-lg border border-dashed border-zinc-200 px-4 py-10 text-center text-sm text-zinc-500">
    <Icon name="inbox" className="size-8 text-zinc-300" />
    <div>{children}</div>
    {action}
  </div>
)

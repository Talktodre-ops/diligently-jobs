import { useRef, useState } from 'react'
import { Link } from 'react-router'
import { FOLLOW_UP_DAYS } from '../../api/types'
import { Icon } from '../../ui/Icon'
import { useModalFocus } from '../../ui/useModalFocus'
import { useMoveReminder, type Reminder } from './api'
import { shortDate } from './format'
import s from './Download.module.css'

type Props = { company: string; role: string | null; score: number | null; reminder: Reminder | null; initialDays: number; onClose: () => void }

/**
 * "Applied." over the whole screen, with the follow-up reminder, which the
 * person can move to another of the Settings choices. Focus starts on the
 * heading, so a screen reader announces it, and Escape goes back to the
 * application.
 */
export function AppliedDone({ company, role, score, reminder: first, initialDays, onClose }: Props) {
  const move = useMoveReminder()
  const [reminder, setReminder] = useState(first)
  const [days, setDays] = useState(initialDays)
  const box = useRef<HTMLDivElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  useModalFocus(box, onClose, title)

  const pick = (d: number) => {
    if (!reminder || d === days || move.isPending) return
    const previous = days
    setDays(d)
    move.mutate(
      { reminderId: reminder.id, days: d },
      { onSuccess: ({ reminder: r }) => setReminder(r), onError: () => setDays(previous) },
    )
  }

  const what = [company, role].filter(Boolean).join(', ')
  return (
    <div ref={box} className={s.done} role="dialog" aria-modal="true" aria-labelledby="applied-title">
      <div className={s.doneInner}>
        <div className={s.tick} aria-hidden="true"><Icon name="check" size={38} strokeWidth={2.4} /></div>
        <h2 id="applied-title" ref={title} tabIndex={-1} className={s.doneTitle}>Applied.</h2>
        <p className={s.doneText}>{what}{score != null ? `, with a match of ${score}.` : '.'}</p>
        {reminder && (
          <div className={s.remind}>
            <div className={s.remindLabel} id="remind-label">Remind me to follow up in</div>
            <div className={s.remindChoices} role="group" aria-labelledby="remind-label">
              {FOLLOW_UP_DAYS.map((d) => (
                <button key={d} type="button" className={s.remindChip} aria-pressed={days === d} onClick={() => pick(d)} disabled={move.isPending && days !== d}>
                  {d} days
                </button>
              ))}
            </div>
            <p className={s.remindText} role="status" aria-live="polite">
              {move.isError
                ? `That did not save: ${move.error.message}`
                : move.isPending
                  ? 'Moving your reminder.'
                  : `We will nudge you on ${shortDate(reminder.due_at)} with a draft ready.`}
            </p>
          </div>
        )}
        <div className={s.doneLinks}>
          <Link to="/" className={s.homeLink}>Back home</Link>
          <Link to="/new" className={s.againLink}>Apply to another job</Link>
          <button type="button" className={s.againLink} onClick={onClose}>Back to this application</button>
        </div>
      </div>
    </div>
  )
}

import { useEffect, useRef, useState } from 'react';
import { cn } from '../lib/utils';

interface OtpInputProps {
  disabled?: boolean;
  hasError?: boolean;
  onComplete: (code: string) => void;
  onChange?: (code: string) => void;
}

export function OtpInput({ disabled, hasError, onComplete, onChange }: OtpInputProps) {
  const [digits, setDigits] = useState<string[]>(['', '', '', '', '', '']);
  const refs = useRef<Array<HTMLInputElement | null>>([]);

  useEffect(() => {
    refs.current[0]?.focus();
  }, []);

  const updateDigits = (next: string[], focusTarget?: number) => {
    setDigits(next);
    const joined = next.join('');
    onChange?.(joined);
    if (focusTarget !== undefined) {
      refs.current[focusTarget]?.focus();
    }
    if (next.every((d) => d !== '')) {
      onComplete(joined);
    }
  };

  const handleInput = (idx: number, raw: string) => {
    const clean = raw.replace(/\D/g, '');
    if (!clean) {
      const next = [...digits];
      next[idx] = '';
      updateDigits(next);
      return;
    }

    if (clean.length > 1) {
      const next = [...digits];
      for (let i = 0; i < 6 - idx && i < clean.length; i++) {
        next[idx + i] = clean[i];
      }
      const nextFocus = Math.min(5, idx + clean.length);
      updateDigits(next, nextFocus);
      return;
    }

    const next = [...digits];
    next[idx] = clean;
    updateDigits(next, idx < 5 ? idx + 1 : undefined);
  };

  const handlePaste = (idx: number, e: React.ClipboardEvent<HTMLInputElement>) => {
    const pasted = e.clipboardData.getData('text').replace(/\D/g, '');
    if (!pasted) return;
    e.preventDefault();
    const next = [...digits];
    const start = pasted.length >= 6 ? 0 : idx;
    for (let i = 0; i < 6 - start && i < pasted.length; i++) {
      next[start + i] = pasted[i];
    }
    updateDigits(next, Math.min(5, start + pasted.length));
  };

  const handleKeyDown = (idx: number, e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Backspace') {
      if (digits[idx]) {
        const next = [...digits];
        next[idx] = '';
        updateDigits(next);
      } else if (idx > 0) {
        const next = [...digits];
        next[idx - 1] = '';
        updateDigits(next, idx - 1);
      }
    } else if (e.key === 'ArrowLeft' && idx > 0) {
      e.preventDefault();
      refs.current[idx - 1]?.focus();
    } else if (e.key === 'ArrowRight' && idx < 5) {
      e.preventDefault();
      refs.current[idx + 1]?.focus();
    }
  };

  return (
    <div className="flex items-center justify-center gap-2">
      {digits.map((d, i) => (
        <div key={i} className={cn(i === 3 && 'ml-2.5')}>
          <input
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="text"
            inputMode="numeric"
            maxLength={1}
            value={d}
            disabled={disabled}
            onChange={(e) => handleInput(i, e.target.value)}
            onPaste={(e) => handlePaste(i, e)}
            onKeyDown={(e) => handleKeyDown(i, e)}
            aria-label={`配对码第 ${i + 1} 位`}
            className={cn(
              'h-12 w-10 rounded-lg border bg-white dark:bg-[#09090B] text-center font-mono tabular-nums text-xl font-semibold text-zinc-900 dark:text-zinc-100 outline-none transition-all',
              hasError
                ? 'border-red-400 dark:border-red-500/70 focus:ring-2 focus:ring-red-500/20'
                : 'border-black/[0.12] dark:border-white/[0.12] focus:border-zinc-900 dark:focus:border-zinc-100 focus:ring-2 focus:ring-zinc-900/10 dark:focus:ring-zinc-100/15',
              disabled && 'opacity-50',
            )}
          />
        </div>
      ))}
    </div>
  );
}

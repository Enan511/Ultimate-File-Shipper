import type { ReactNode } from 'react';
import { AnimatePresence, motion } from 'framer-motion';

export const spring = { type: 'spring', stiffness: 420, damping: 32 } as const;

/** Rolls only the characters that changed, like an odometer. */
export function RollingText({ value }: { value: string }) {
  const characters = [...value];
  return (
    <span className="rolling">
      <span className="sr-only">{value}</span>
      <span aria-hidden="true">
        {characters.map((character, index) => (
          // Counting from the right keeps units in place as numbers grow.
          <span className="rolling-slot" key={characters.length - index}>
            <AnimatePresence mode="popLayout" initial={false}>
              <motion.span
                key={character}
                initial={{ y: '70%', opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: '-70%', opacity: 0 }}
                transition={{ duration: 0.22 }}
              >
                {character}
              </motion.span>
            </AnimatePresence>
          </span>
        ))}
      </span>
    </span>
  );
}

/** Swaps one icon or label for another with a small pop. */
export function Swap({ id, children }: { id: string; children: ReactNode }) {
  return (
    <AnimatePresence mode="wait" initial={false}>
      <motion.span
        className="swap"
        key={id}
        initial={{ scale: 0.4, opacity: 0, rotate: -20 }}
        animate={{ scale: 1, opacity: 1, rotate: 0 }}
        exit={{ scale: 0.4, opacity: 0 }}
        transition={{ duration: 0.13 }}
      >
        {children}
      </motion.span>
    </AnimatePresence>
  );
}

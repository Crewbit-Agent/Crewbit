/** Mirrors the backend rule (`initials` in crew.rs): trimmed name, first two characters, upper-cased, Unicode-aware. */
export const crewInitials = (name: string): string => [...name.trim()].slice(0, 2).join('').toUpperCase();

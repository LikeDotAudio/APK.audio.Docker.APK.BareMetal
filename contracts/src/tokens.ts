// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// The brand's visual constants — the TypeScript reader for `tokens/brand.json`.
//
// The accent was written out 914 times across 404 files and declared nowhere;
// `tokens/brand.json` is the one place it is stated. The decision that put it in
// this package, and the category error it knowingly tolerates — a colour beside
// `schemas/` — is `002_🏛⚖📜 Philosophy/Styles/where a design token lives.md`.
//
// A CONSUMER MAY IMPORT THE JSON DIRECTLY INSTEAD, AND THAT IS NOT A WORKAROUND.
// Every path in this repository contains a `:`, and npm's resolution splits on
// it, so a `file:` dependency on this package is hostile in a way a relative
// path is not. Kad reads `../../../../APK:BareMetal/contracts/tokens/brand.json`
// and typechecks and builds. This module is for consumers that already depend on
// `@apkaudio/contracts` and want the value named rather than pathed.
import brand from '../tokens/brand.json' with { type: 'json' };

/** The accent. Active tool, selected row, focus ring, PWA `theme_color`. */
export const ACCENT: string = brand.accent.hex;

/** Hover state for solid-accent buttons. */
export const ACCENT_HOVER: string = brand.accentHover.hex;

/** Hover wash for menu rows on dark panels — the accent at 18% over a dark ground. */
export const ACCENT_TINT: string = brand.accentTint.rgba;

/** Text and icons sitting on an accent fill. */
export const ON_ACCENT: string = brand.onAccent.hex;

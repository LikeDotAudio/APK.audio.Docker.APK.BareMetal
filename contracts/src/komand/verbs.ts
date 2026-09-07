// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * The RUNTIME komand contract — guidelines Y7 and finding #2: the verbs never
 * appear in the definition files; they arrive over MQTT as the `komand_handler`
 * block inside the GUI value envelope (apkaudio-komand/src/models.rs:9). This is
 * the second of the two KOMAND contracts (the in-file binding block is
 * layout/komand-binding.ts).
 *
 * Note the wire shape is LOOSER than the authoring shape: the agent
 * deserializes every field with #[serde(default)], so absent fields become
 * ""/false rather than errors. Schema'd as it exists.
 */
import { z } from 'zod'

import { KOMAND_VERB_VALUES } from '../layout/komand-binding.js'

/** models.rs `KomandHandler` — every field defaulted on the wire. */
export const KomandHandlerWireSchema = z.object({
  enable: z.boolean().default(false),
  komand_type: z.string().default(''), // "set" | "rig" | "nab" | "do" by convention; agent lowercases
  sub_path: z.string().default(''),
  command: z.string().default(''),
  input_name: z.string().default(''),
  converter: z.string().default(''),
})
export type KomandHandlerWire = z.infer<typeof KomandHandlerWireSchema>

/** models.rs `IncomingMessage` — the envelope the KOMAND agent reads off APK.audio/Gui/#. */
export const KomandIncomingMessageSchema = z.object({
  handler: z.string().default(''),
  komand_handler: KomandHandlerWireSchema.nullable().optional(),
})
export type KomandIncomingMessage = z.infer<typeof KomandIncomingMessageSchema>

export { KOMAND_VERB_VALUES }

// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * BareMetalTelemetry — the retained table a `System/BareMetal/…` leaf answers
 * with. (PLAN-131.05 step 2, the F3 gap in the Bare Metal Consistency Audit.)
 *
 * WHY THIS SHAPE AND NOT AN INVENTED ONE
 *
 * 441 topics under `APK.audio/System/BareMetal/` were declared with no schema
 * describing anything on them. That is normally where a contract gets guessed
 * at. It is not guessed at here, because the manifests already state it: of the
 * 316 `OcaTable` blocks under `APK:BareMetal/`, **263 declare exactly one set
 * of columns** —
 *
 *     node · key · value · unit · quality · last_seen
 *
 * — one per `System/BareMetal/ESP32/{node}/…` leaf, and every one of them is
 * byte-identical to the others. Six columns restated 263 times is a contract
 * that was written down and never typed. This file types it and adds nothing:
 * every field below is one of those columns and there is no seventh.
 *
 * IT IS A ROW SHAPE, NOT A FAMILY PAYLOAD, AND THE DIFFERENCE IS THE WHOLE
 * REASON THIS FILE COULD BE WRITTEN
 *
 * `topics/tree.ts` gives `bareMetal`, `bareMetalCommand` and `bareMetalStream`
 * a `payload` cell of `'-'`, and the measurement behind that is right: each of
 * those FAMILIES carries more than one shape — the manifests' table, the
 * probes' retained `status` document, `mqtt_agent.py`'s `config`, the
 * SpaceNavigator's six axes, a `_GuiActuator` one-shot. Naming one of them as
 * the family's payload would be picking a contract on somebody else's behalf.
 *
 * So this schema does not claim the family. It describes the ONE shape the
 * manifests unanimously declare, so that the 263 leaves that already promise it
 * have something to be checked against; whether a family's `payload` cell comes
 * to name it, or the families split until each carries one shape, is a wire
 * decision that stays open and is not made by this file existing.
 *
 * THE PAYLOAD IS A BARE ARRAY
 *
 * `OcaTable.jsx` takes the retained value and, when it is an array, renders it
 * as the rows — falling back to `config.data`, the cold-start snapshot, until
 * one lands. It also unwraps a handful of container keys (`data`, `rows`,
 * `records`, …) from publishers that wrap. The contract is the bare array,
 * because that is what the renderer's own preferred path takes and the
 * unwrapping is tolerance for what already exists rather than an invitation.
 *
 * `value` IS A SCALAR AND MAY BE NULL
 *
 * A telemetry row is one reading of one key on one node, and a compound reading
 * is several rows rather than a nested object — the same argument
 * `ControlValueSchema` makes for its own `value`. `null` is admitted and the
 * others are not: a node that has the key but no reading for it yet is a real
 * state on a RETAINED topic, and forcing it to send `""` or `0` would make an
 * unknown indistinguishable from a measurement.
 *
 * `quality` IS AN OPEN STRING, DELIBERATELY
 *
 * Not one of the 263 declarations carries a row, so there is no vocabulary on
 * the bus to read off, and inventing `good | bad | uncertain` here would be
 * exactly the invention this file exists not to make. It is typed as the
 * non-empty string the column is and left to be closed when a publisher exists
 * to close it against.
 */
import { z } from 'zod'

/**
 * One reading, in the columns the manifests name — in the manifests' order,
 * so the two can be read side by side.
 */
export const BareMetalTelemetryRowSchema = z
  .object({
    /** Which node reported it. The `{node}` segment of the topic it arrived on. */
    node: z.string().min(1),
    /** What was read. Stable and machine-readable — `heap_free`, `rssi`. */
    key: z.string().min(1),
    /**
     * The reading. Scalar or `null`; see the header. A compound reading is
     * several rows.
     */
    value: z.union([z.number(), z.string(), z.boolean(), z.null()]),
    /**
     * What the number means. Omitted for dimensionless readings, never `''` —
     * an empty string reads as "unknown", which is a different claim.
     */
    unit: z.string().min(1).optional(),
    /** Whether the node trusts it. Open vocabulary; see the header. */
    quality: z.string().min(1).optional(),
    /**
     * When the node last had this reading — NOT when the table was published.
     * On a retained topic those diverge the moment one key stops updating, and
     * a table where every row carries the publish time cannot show that.
     */
    last_seen: z.iso.datetime(),
  })
  .describe('BareMetalTelemetryRow: one reading of one key on one bare-metal node.')
export type BareMetalTelemetryRow = z.infer<typeof BareMetalTelemetryRowSchema>

/**
 * The retained document: the whole table, as the leaf answers with it.
 *
 * An empty array is valid and means "this leaf exists and has nothing to
 * report", which is a different answer from an absent retained message and
 * worth being able to say.
 */
export const BareMetalTelemetrySchema = z
  .array(BareMetalTelemetryRowSchema)
  .describe('BareMetalTelemetry: the retained row table on a System/BareMetal leaf.')
export type BareMetalTelemetry = z.infer<typeof BareMetalTelemetrySchema>

/**
 * The columns, as a list, for a reader that draws the table rather than parses
 * it — and as the thing a manifest's `headers` array is compared against.
 *
 * Derived from the schema rather than typed a second time: a column added above
 * and forgotten here is precisely the drift that made six columns restated 263
 * times worth typing in the first place.
 */
export const BAREMETAL_TELEMETRY_COLUMNS = Object.keys(
  BareMetalTelemetryRowSchema.shape,
) as ReadonlyArray<keyof BareMetalTelemetryRow>

// Commands as data (backlog 46): one user action, sent to the core with `model.execute(command)`.
// The types are generated from the Rust ones (backlog 51): `cargo test -p archimate-core --features ts`
// writes web/src/generated; CI checks they are up to date.

export type { BoundsChange } from "./generated/BoundsChange";
export type { Command } from "./generated/Command";
export type { Created } from "./generated/Created";
export type { EditError } from "./generated/EditError";
export type { Outcome } from "./generated/Outcome";
export type { Property } from "./generated/Property";
export type { Violation } from "./generated/Violation";

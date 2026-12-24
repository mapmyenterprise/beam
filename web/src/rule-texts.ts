// Why Archi's rules do not allow a relationship, in words (crates/archimate-core/src/rules.rs, `Violation`).

import type { Violation } from "./generated/Violation";
import { t } from "./i18n";

export const RULE_TEXT: Record<Violation["reason"], string> = {
  "not-allowed": t("not allowed between these types"),
  "dangling-reference": t("points to a missing concept"),
  "unknown-type": t("unknown type"),
  "own-endpoint": t("attached to its own endpoint"),
  "junction-indirect": t("invalid through the junction"),
  "junction-mixed-types": t("mixed relationship types on a junction"),
};

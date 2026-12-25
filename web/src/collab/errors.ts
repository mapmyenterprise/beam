// A failed request to the Beam server, in words (backlog 19.3, stories 137-139). The server's
// `error` codes are in ApiError.code; its messages are English and only a fallback.

import { t } from "../i18n";
import { ApiError } from "./api";

/** Words for a failed request. */
export function describeApiError(e: unknown): string {
  if (!(e instanceof ApiError)) return e instanceof Error ? e.message : String(e);
  switch (e.code) {
    case "wrong-password":
      return t("The current password is wrong.");
    case "too-many-attempts":
      return t("Too many wrong passwords. Wait a minute and try again.");
    case "last-admin":
      return t("The server keeps at least one administrator. Make someone else an administrator first.");
    case "last-owner":
      return t("A model keeps at least one owner. Make someone else an owner first.");
    case "exists":
      return t("A user with this name exists already.");
    case "too-many-tokens":
      return t("You have as many access tokens as one user may have. Revoke one first.");
    case "invalid-invite":
      return t("This link is not valid. It may have been revoked: ask the owner of the model for a new one.");
    case "invite-expired":
      return t("This link has expired. Ask the owner of the model for a new one.");
    case "invite-used":
      return t("This link was already used by someone else. Ask the owner of the model for a new one.");
    case "bad-request": {
      // The rules for a password and a user name, in words.
      const least = /at least (\d+) characters/.exec(e.message);
      if (least) return t("The password needs at least {n} characters.", { n: least[1] });
      if (/at most/.test(e.message)) return t("The password is too long.");
      if (/must differ/.test(e.message)) return t("The new password must differ from the current one.");
      if (/user name has/.test(e.message)) return t("A user name has 1 to 64 of a-z, 0-9, '.', '-', '_' and '@'.");
      break;
    }
  }
  switch (e.kind) {
    case "unauthorized":
      return t("You are not signed in, or your session has ended.");
    case "forbidden":
      return t("You have no access to this.");
    case "not-found":
      return t("Not found on the server.");
    case "rate-limited":
      return t("Too many tries. Wait a moment and try again.");
    case "too-large": {
      const limit = Number(/at most (\d+) bytes/.exec(e.message)?.[1]);
      if (!limit) return t("The file is too large for the server.");
      const size = `${Math.round(limit / 1e5) / 10} MB`;
      return /unpacked/.test(e.message)
        ? t("The model is too large for the server: at most {limit}, unpacked and with its images.", { limit: size })
        : t("The file is too large for the server: at most {limit}.", { limit: size });
    }
    case "network":
      return t("The server cannot be reached.");
    default:
      return t("The server answered: {message}", { message: e.message || String(e.status) });
  }
}

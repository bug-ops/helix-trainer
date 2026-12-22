---
aliases:
  - Failure Notifications Have an Error Title (delta)
tags:
  - sdd
  - delta
  - ui
created: 2026-12-21
status: implemented
related:
  - "[[data-and-runtime-hardening/spec]]"
  - "[[constitution]]"
---

# Delta: Failure Notifications Have an Error Title

> [!info] Change
> **Issues**: #741. Merged into [[data-and-runtime-hardening/spec]] on 2026-12-22.

## ADDED

### FR-173

A notification that reports a failure (a `UserError`, a failed profile save, a profile or configuration that could not be loaded, an invalid keymap) SHALL carry a localized error title, never the informational "Info" title. Informational notifications keep their titles. The choice is an exhaustive match over the notification type, so a new type cannot default silently.

**Priority**: must

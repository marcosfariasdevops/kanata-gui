#!/bin/sh
# Sourced after packaging/package.env, from the repository root, with $part set to a packaged frontend (empty: kde) or common:
# sets FRONTENDS (PACKAGED_FRONTENDS), FRONTEND (empty for common: no frontend is built), PACKAGE (the frontend's package and
# binary, NAME-<frontend>), APP_ID and SUMMARY from the frontend's lines in packaging/package.env, and fails on a frontend that is
# not packaged. The one place the scripts turn a frontend's name into its identity.
#   part=kde; . packaging/package.env; . scripts/package/frontend.sh
FRONTENDS=$(printf '%s' "$PACKAGED_FRONTENDS" | xargs)
[ -n "$FRONTENDS" ] || { echo "packaging/package.env packages no frontend (PACKAGED_FRONTENDS)" >&2; exit 1; }
FRONTEND=${part:-kde} PACKAGE='' APP_ID='' SUMMARY=$COMMON_SUMMARY
if [ "$FRONTEND" = common ]; then
  FRONTEND=
else
  case " $FRONTENDS " in
    *" $FRONTEND "*) ;;
    *) echo "unknown frontend $FRONTEND (the packaged ones: $FRONTENDS, or common)" >&2; exit 2 ;;
  esac
  upper=$(printf '%s' "$FRONTEND" | tr '[:lower:]-' '[:upper:]_')
  # why: the variable's name is built from the frontend's; the list was checked above, so it is a plain word
  eval "APP_ID=\${${upper}_APP_ID:?} SUMMARY=\${${upper}_SUMMARY:?}"
  PACKAGE=$NAME-$FRONTEND
fi
export FRONTENDS FRONTEND PACKAGE APP_ID SUMMARY

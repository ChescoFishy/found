"""How the disk image looks when it opens, for dmgbuild (scripts/make-dmg.sh)."""

import os

app = defines["app"]  # noqa: F821, given by dmgbuild

format = "ULMO"
filesystem = "APFS"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "app/resources/AppIcon.icns"
background = "assets/dmg/background.tiff"

window_rect = ((240, 240), (640, 400))
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
arrange_by = None
icon_size = 128
text_size = 13
icon_locations = {os.path.basename(app): (150, 190), "Applications": (490, 190)}
# No hide_extensions: what it writes on the app breaks its signature.

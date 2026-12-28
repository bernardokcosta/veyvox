/**
 * Game icon uploads: the desktop client extracts an icon for a detected game
 * from the player's own machine (Steam's library cache, Flatpak exports, GOG
 * and AppImage directories, .desktop entries) and uploads it to the user's
 * own instance, so an activity can carry an icon URL nothing third-party
 * hosts. Mirrors the personal sticker limits in shape.
 */

/** Most bytes one game icon upload may carry (before the server re-encodes). */
export const MAX_GAME_ICON_BYTES = 512 * 1024;

export interface GameIconUpload {
  id: string;
  url: string;
}

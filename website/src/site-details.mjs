/** The address of the live site. Canonical links, robots.txt and the sitemap are made from it. */
export const SITE_URL = 'https://snowrunner-mod-manager.web.app';

export const REPOSITORY_URL = 'https://github.com/Akahadaka/SnowMan';

/** GitHub sends this to the newest release, or to an empty list while there is none. */
export const DOWNLOAD_URL = `${REPOSITORY_URL}/releases/latest`;

/** Set this to true once the first release is on GitHub. Until then the site says there is none yet. */
export const HAS_RELEASE = false;

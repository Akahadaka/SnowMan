/** The address of the live site. Canonical links, robots.txt and the sitemap are made from it. */
export const SITE_URL = 'https://snowrunner-mod-manager.web.app';

export const REPOSITORY_URL = 'https://github.com/Akahadaka/SnowMan';

/** GitHub sends this to the newest release, or to an empty list while there is none. */
export const DOWNLOAD_URL = `${REPOSITORY_URL}/releases/latest`;

/** Whether there is a release to download. CI asks GitHub (website.yml). Until then the site says there is none yet. */
export const HAS_RELEASE = process.env.HAS_RELEASE === 'true';

/**
 * The id of the web stream in Google Analytics, G-XXXXXXXXXX. While it is empty, the site has no Google tag, no cookie
 * question and no "Cookie settings". Fill in the two values below first: a test fails otherwise. The variable is only
 * for test builds.
 */
export const GOOGLE_TAG_ID = process.env.TEST_GOOGLE_TAG_ID ?? '';

/** Who is responsible for the data, on the privacy page. While one is empty, the page says that they are missing. */
export const PRIVACY_NAME = 'Andrew Nash';
/** The email address for questions about data and requests to delete it. */
export const PRIVACY_CONTACT = 'akahadaka+snowman@gmail.com';

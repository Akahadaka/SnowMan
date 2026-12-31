import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import { REPOSITORY_URL, SITE_URL } from './src/site-details.mjs';

export default defineConfig({
  site: SITE_URL,
  // Matches `trailingSlash` in firebase.json, so that each page has one address.
  trailingSlash: 'always',
  integrations: [
    starlight({
      title: 'SnowMan',
      description: 'A mod manager for SnowRunner on Windows.',
      logo: { src: './src/assets/snowman-logo.svg' },
      favicon: '/favicon.svg',
      locales: { root: { label: 'English', lang: 'en-GB' } },
      social: [{ icon: 'github', label: 'SnowMan on GitHub', href: REPOSITORY_URL }],
      editLink: { baseUrl: `${REPOSITORY_URL}/edit/develop/website/` },
      customCss: ['./src/styles/theme.css'],
      components: {
        Head: './src/components/docs-head.astro',
        Footer: './src/components/docs-footer.astro',
      },
      sidebar: [
        {
          label: 'Start here',
          items: [
            'docs',
            'docs/getting-started',
            'docs/everyday-use',
            'docs/how-the-game-stays-safe',
            'profiles',
          ],
        },
        {
          label: 'Mods',
          items: [
            'docs/mod-versions',
            'docs/mods-from-nexus-mods',
            'docs/reshade-add-ons',
            'docs/mods-that-start-switched-off',
            'docs/playing-together',
          ],
        },
        { label: 'Saves', items: ['docs/going-back-to-a-save'] },
        { label: 'The game', items: ['docs/steam-and-epic', 'docs/game-updates'] },
        { label: 'Privacy', items: ['docs/usage-data', 'privacy'] },
        { label: 'When something is wrong', items: ['docs/troubleshooting', 'docs/logs'] },
      ],
    }),
  ],
});

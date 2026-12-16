// schema.org JSON-LD, so search engines and agents read the same facts as people.
import { minMacOS, origin, tagline, toPlain, type Fact } from './facts.ts';
import { repo } from './links.ts';

/** The app and the site, as one graph. Every page that describes tandem as a whole carries it. */
export function appGraph(version: string | undefined): object {
  return {
    '@context': 'https://schema.org',
    '@graph': [
      {
        '@type': 'WebSite',
        '@id': `${origin}/#website`,
        name: 'tandem',
        url: `${origin}/`,
        description: `${tagline}.`,
        about: { '@id': `${origin}/#app` },
      },
      {
        '@type': 'SoftwareApplication',
        '@id': `${origin}/#app`,
        name: 'tandem',
        alternateName: 'tandem browser',
        description: 'A Mac browser that gets each page ready before you click, and stays light on memory. Open source, and your agents can use it too.',
        url: `${origin}/`,
        applicationCategory: 'BrowserApplication',
        operatingSystem: `macOS ${minMacOS} or later`,
        processorRequirements: 'Apple silicon',
        ...(version ? { softwareVersion: version } : {}),
        offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
        isAccessibleForFree: true,
        license: 'https://www.apache.org/licenses/LICENSE-2.0',
        downloadUrl: `${origin}/download`,
        sameAs: [repo],
      },
    ],
  };
}

/** A FAQ page's questions and answers, as plain text. Only for a page that is a FAQ. */
export function faqPage(facts: Fact[]): object {
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: facts.map((fact) => ({
      '@type': 'Question',
      name: fact.question,
      acceptedAnswer: { '@type': 'Answer', text: fact.answer.map(toPlain).join(' ') },
    })),
  };
}

/** JSON for a `<script type="application/ld+json">`, safe to put inside HTML. */
export function jsonLd(data: object): string {
  return JSON.stringify(data).replace(/</g, '\\u003c');
}

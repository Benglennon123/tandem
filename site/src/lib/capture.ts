// Sends one anonymous event to PostHog from the server. A lost event is fine, so this
// never throws and never waits long.
import { POSTHOG_HOST } from 'astro:env/server';
import { PUBLIC_POSTHOG_KEY } from 'astro:env/client';

export async function capture(
  event: string,
  distinctId: string | undefined,
  properties: Record<string, unknown>,
): Promise<void> {
  if (!PUBLIC_POSTHOG_KEY) return;
  try {
    await fetch(`${POSTHOG_HOST}/i/v0/e/`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({
        api_key: PUBLIC_POSTHOG_KEY,
        event,
        distinct_id: distinctId ?? crypto.randomUUID(),
        // Visitors and apps stay anonymous, so an event never creates a person in PostHog.
        properties: { ...properties, $process_person_profile: false },
      }),
      signal: AbortSignal.timeout(800),
    });
  } catch {
    // Analytics never holds up a download or an update.
  }
}

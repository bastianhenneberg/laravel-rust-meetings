import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Toaster } from 'sonner';
import { describe, expect, it } from 'vite-plus/test';

import { TranscriptReadyToast } from '../vendor/meetings/ready';
import { base, grace, hear, inLocale, text, visits } from './meetings';

describe.each(['de', 'en'])('the notice of a finished transcript in %s', (locale) => {
    it('names the meeting and opens it', async () => {
        inLocale(locale);
        render(
            <>
                <Toaster />
                <TranscriptReadyToast me={grace} base={base} />
            </>,
        );

        await hear('TranscriptReady', { meeting_id: 8, title: 'Sprint review', transcript_id: 3, missing_parts: 0 });
        await screen.findByText(text(locale, 'meetings.transcript.ready', { title: 'Sprint review' }));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.transcript.read') }));

        expect(visits()).toHaveBeenCalledWith(`${base}/8`);
    });

    it('has words for a meeting without a title', async () => {
        inLocale(locale);
        render(
            <>
                <Toaster />
                <TranscriptReadyToast me={grace} base={base} />
            </>,
        );

        await hear('TranscriptReady', { meeting_id: 9, title: null, transcript_id: 4, missing_parts: 1 });

        await screen.findByText(text(locale, 'meetings.transcript.ready_untitled'));
    });
});

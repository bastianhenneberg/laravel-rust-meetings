import { useId, useState } from 'react';

import { Field, FieldLabel } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { type MeetingSettings } from '@/wayfinder/pages';

import { meetingsApi, toast } from './api';
import { useTranslation } from './i18n';
import { useRefusalToast } from './shown';

/** The switch that turns the reader's ringtone on and off, saved at once. */
export function RingtoneSetting({ base, settings }: { base: string; settings: MeetingSettings }) {
    const { t } = useTranslation();
    const id = useId();
    const refused = useRefusalToast();
    const [on, setOn] = useState(settings.ring_sound);
    const [saving, setSaving] = useState(false);

    const change = async (ring_sound: boolean) => {
        setOn(ring_sound);
        setSaving(true);
        try {
            await meetingsApi(base).changeSettings({ ring_sound });
            toast('success', ring_sound ? 'meetings.toasts.ringtone_on' : 'meetings.toasts.ringtone_off');
        } catch (error) {
            setOn(!ring_sound);
            refused(error);
        } finally {
            setSaving(false);
        }
    };

    return (
        <Field orientation="horizontal" className="w-auto">
            <Switch id={id} checked={on} disabled={saving} onCheckedChange={(checked) => void change(checked)} />
            <FieldLabel htmlFor={id}>{t('meetings.settings.ringtone')}</FieldLabel>
        </Field>
    );
}

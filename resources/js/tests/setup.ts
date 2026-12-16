import { http, router } from '@inertiajs/react';
import { cleanup } from '@testing-library/react';
import { afterEach, vi } from 'vite-plus/test';

// The page reads its props through usePage, which a test hands in; the document head belongs to the app around it.
// Visits and toasts go through the one router and the requests through Inertia's HTTP client, which a test watches
// and answers instead of a server. Echo hands each listener to the test, which plays the server's part.
vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: vi.fn(),
}));

vi.mock('@laravel/echo-react', () => ({
    useEcho: vi.fn(),
}));

for (const method of ['visit', 'reload', 'flash'] as const) {
    vi.spyOn(router, method).mockImplementation(() => undefined);
}

vi.spyOn(http, 'getClient');

afterEach(() => {
    cleanup();
    sessionStorage.clear();
    vi.clearAllMocks();
    vi.useRealTimers();
});

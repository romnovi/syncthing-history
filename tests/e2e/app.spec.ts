import { expect, test as base, type Page } from '@playwright/test';

// Fails a test on any script error, including content security policy violations.
const test = base.extend<{ page: Page }>({
  page: async ({ page }, use) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
    await use(page);
    expect(errors).toEqual([]);
  },
});

// Tests tagged @server cannot run on the demo: they change what the server answers, or
// need another folder than Notes, which is the only one there.

const list = (page: Page) => page.getByRole('region', { name: 'Files' });
const detail = (page: Page) => page.getByRole('main');
const versions = (page: Page) => detail(page).getByRole('listitem');
const changes = (page: Page) => detail(page).getByRole('region', { name: 'Changes' });
const rows = (page: Page) => changes(page).getByRole('row');

/** Opens a file directly, showing one of its versions. */
const open = (page: Page, folder: string, path: string, more = 'v=live') =>
  page.goto(`${process.env.BASE_URL}/#${new URLSearchParams({ tab: 'history', folder, path })}&${more}`);

/** Opens all groups of the history. */
async function openGroups(page: Page) {
  const closed = list(page).locator('details:not([open]) > summary');
  await expect(list(page).locator('summary').first()).toBeVisible();
  while (await closed.count()) await closed.first().click();
}

test.beforeEach(async ({ page }) => {
  await page.goto(`${process.env.BASE_URL}/#tab=history`);
});

test('recent changes lead to the history of a file', async ({ page, isMobile }) => {
  const first = list(page).getByRole('link', { name: 'Shopping.md' }).first();
  await expect(first).toContainText('Notes');
  await first.click();
  // The entry opens the change it stands for, already compared.
  await expect(rows(page).filter({ hasText: 'eggs' })).toHaveText(/−- eggs/);
  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();

  await expect(page).toHaveTitle('Shopping.md · Syncthing history');
  await expect(detail(page).getByRole('heading', { name: 'Shopping.md' })).toBeVisible();
  await expect(detail(page)).toContainText('4 saved versions');
  await expect(versions(page)).toHaveCount(5);
  await expect(versions(page).first()).toContainText('Current file');

  await page.goBack();
  if (isMobile) await page.goBack();
  await expect(page).toHaveTitle('Syncthing history');
  await expect(first).toBeVisible();
});

test('the version is shown at the top', async ({ page }) => {
  await expect(page.getByText(/^v\d+\.\d+\.\d+$/)).toBeVisible();
});

test('files can be browsed by directory', async ({ page }) => {
  await page.getByRole('link', { name: 'Files', exact: true }).click();
  // In the demo this is the current directory already, as there is only one folder.
  const root = list(page).getByRole('link', { name: /^Notes/ });
  await root.click();
  await list(page).getByRole('link', { name: /^Journal/ }).click();
  await list(page).getByRole('link', { name: /^2026/ }).click();
  await expect(list(page).getByRole('link', { name: /^Plans for spring\.md/ })).toContainText('2 versions');

  await page.getByRole('navigation', { name: 'Directory' }).getByRole('link', { name: 'Notes' }).click();
  await expect(list(page).getByRole('link', { name: /^Recipes/ })).toContainText('2 files');
  await expect(list(page).getByRole('link', { name: /^Old idea\.txt/ })).toHaveCount(0);
  const deleted = page.getByRole('checkbox', { name: 'Show deleted files' });
  await expect(deleted).not.toBeChecked();
  await deleted.check();
  await expect(list(page).getByRole('link', { name: /^Old idea\.txt/ })).toContainText('deleted');
  await page.reload();
  await expect(deleted).toBeChecked();
});

test('new files are listed as added', async ({ page, isMobile }) => {
  const added = list(page).getByRole('link', { name: 'Books to read.md' });
  await expect(added).toHaveCount(1);
  await expect(added).toContainText('added');
  await added.click();
  // Nothing to compare with, so there is one line number, not an old and a new one.
  await expect(rows(page).filter({ hasText: 'The Left Hand of Darkness' }).getByRole('cell')).toHaveText(['3', '- The Left Hand of Darkness']);
  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();
  await expect(detail(page).getByRole('region', { name: 'Versions' })).toContainText('Added ');
  await expect(versions(page)).toHaveCount(1);

  await page.getByRole('searchbox').fill('books');
  await expect(list(page).getByRole('link')).toContainText([/Books to read\.md.*added /]);
});

test('the page starts with the history, grouped by time', async ({ page }) => {
  await page.goto(process.env.BASE_URL!);
  const tabs = page.getByRole('navigation', { name: 'Lists' }).getByRole('link');
  await expect(tabs).toHaveText(['History', 'Files', 'Conflicts 3']);
  await expect(tabs.first()).toHaveAttribute('aria-current', 'page');
  const periods = list(page).getByRole('heading');
  await expect(periods.first()).toHaveText('today');
  await expect(periods.last()).toHaveText(/^(last week|this month|[A-Z][a-z]+( \d{4})?)$/);
  await tabs.nth(1).click();
  await expect(tabs.nth(1)).toHaveAttribute('aria-current', 'page');
  await expect(list(page).getByRole('link', { name: /^Notes/ })).toBeVisible();
  await page.reload();
  await expect(tabs.nth(1)).toHaveAttribute('aria-current', 'page');
});

/** The demo has names for the devices in the sample data; the server has no Syncthing to ask here. */
const device = async (page: Page, id: string, name: string) =>
  (await page.getByRole('link', { name: 'Demo data' }).count()) ? name : `device ${id}`;

test('conflicts are listed and compared with the current file', async ({ page, isMobile }) => {
  await page.getByRole('link', { name: /^Conflicts/ }).click();
  await expect(list(page)).toContainText('Two devices changed the same file');
  const found = list(page).getByRole('link', { name: /Lisbon|Pancakes/ });
  await expect(found).toHaveCount(3);
  await expect(found.filter({ hasText: 'Pancakes.txt' })).toContainText(`The change from ${await device(page, 'HIJKLMN', 'Phone')} won`);
  await found.filter({ hasText: 'Trip to Lisbon.md' }).first().click();
  const about = detail(page).getByRole('region', { name: 'About this conflict' });
  await expect(about.getByRole('term')).toHaveText([/^− Trip to Lisbon\.md$/, /^\+ Trip to Lisbon\.sync-conflict-\d{8}-\d{6}-ABCDEFG\.md$/]);
  await expect(about.getByRole('definition').first()).toHaveText(`The current file. The change from ${await device(page, 'ABCDEFG', 'Laptop')} won.`);
  await expect(rows(page).filter({ hasText: 'Bring the camera' })).toHaveText(/\+- Bring the camera/);
  await expect(rows(page).filter({ hasText: 'Tram 28' })).toHaveText(/−- Tram 28/);
  await expect(about).toContainText('+ lines are only in the copy');
  await expect(changes(page).getByRole('combobox')).toHaveValue('live');

  // It can be compared with older versions as well, but it is not one of them.
  await changes(page).getByRole('combobox').selectOption({ index: 3 });
  await expect(rows(page).filter({ hasText: 'Tram 28' })).toHaveCount(0);
  await expect(about).not.toContainText('only in the copy');
  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();
  await expect(detail(page)).toContainText('1 saved version, 2 conflict copies');
  await expect(detail(page).getByRole('list', { name: 'Conflict copies' }).getByRole('listitem')).toHaveCount(2);
  await versions(page).filter({ hasText: 'Current file' }).getByRole('link').click();
  await expect(rows(page).filter({ hasText: 'Tram 28' })).toHaveText(/\+- Tram 28/);
  await expect(about).toHaveCount(0);
});

test('a conflict copy is shown when a deletion won', async ({ page, isMobile }) => {
  await page.getByRole('link', { name: /^Conflicts/ }).click();
  const found = list(page).getByRole('link', { name: 'Pancakes.txt' });
  await expect(found).toContainText('deleted');
  await found.click();
  await expect(detail(page)).toContainText('Flour, milk, a pinch of salt.');
  await expect(detail(page)).toContainText(`Deleted. The change from ${await device(page, 'HIJKLMN', 'Phone')} won.`);
  await expect(detail(page)).toContainText('Only the conflict copy is left');
  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();
  await expect(detail(page)).toContainText('0 saved versions, 1 conflict copy, file deleted');
});

test('conflicts are marked in the history, and a copy leads to its file', async ({ page, isMobile }) => {
  await openGroups(page);
  const all = list(page).getByRole('link', { name: /Trip to Lisbon\.md.*conflict/ });
  await expect(all).toHaveCount(2);
  const found = all.and(page.locator('[href*="ABCDEFG"]'));
  await expect(found.getByText('conflict', { exact: true })).toHaveCSS('font-size', '12px');
  await found.click();
  await expect(rows(page).filter({ hasText: 'Bring the camera' })).toHaveText(/\+- Bring the camera/);
  if (isMobile) await page.goto(`${process.env.BASE_URL}/#tab=history`);

  await page.getByRole('searchbox').fill('lisbon sync-conflict abcdefg');
  const copy = list(page).getByRole('link', { name: 'sync-conflict' });
  await expect(copy.getByText('conflict', { exact: true })).toBeVisible();
  await copy.click();
  await expect(detail(page)).toContainText('This is a conflict copy.');
  await page.getByRole('link', { name: 'Compare it with Trip to Lisbon.md' }).click();
  await expect(detail(page).getByRole('heading', { name: 'Trip to Lisbon.md' })).toBeVisible();
  await expect(rows(page).filter({ hasText: 'Tram 28' })).toHaveText(/−- Tram 28/);
});

test('conflict copies are grouped with their file, or listed one by one', async ({ page, isMobile }) => {
  await page.goto(`${process.env.BASE_URL}/#tab=files&scope=Notes`);
  const group = page.getByRole('checkbox', { name: 'Group conflicts' });
  const found = list(page).getByRole('listitem').filter({ hasText: 'Trip to Lisbon' });
  await expect(group).toBeChecked();
  await expect(found).toHaveText(/^Trip to Lisbon\.md\s*2 conflicts\s*1 version/);
  await found.getByRole('link').click();
  await expect(detail(page).getByRole('list', { name: 'Conflict copies' }).getByRole('listitem')).toHaveCount(2);
  if (isMobile) await page.goto(`${process.env.BASE_URL}/#tab=files&scope=Notes`);

  await group.uncheck();
  await expect(found).toHaveCount(3);
  await expect(found.filter({ has: page.getByText('conflict', { exact: true }) })).toHaveCount(2);
  await page.reload();
  await expect(group).not.toBeChecked();
  await expect(found).toHaveCount(3);
  await group.check();
  await expect(found).toHaveCount(1);

  // Its file is gone, so the copy must not disappear as well.
  await list(page).getByRole('link', { name: /^Recipes/ }).click();
  await expect(list(page).getByRole('listitem').filter({ hasText: 'Pancakes.sync-conflict-' })).toHaveCount(1);

  // A search finds the copies themselves.
  await page.getByRole('searchbox').fill('bring the camera');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await expect(list(page).getByRole('link', { name: /Trip to Lisbon\.sync-conflict-.*conflict/ })).toHaveCount(1);
});

test('without conflicts there is no tab for them', { tag: '@server' }, async ({ page }) => {
  await page.getByRole('combobox', { name: 'Folder' }).selectOption('Photos');
  await expect(page.getByRole('navigation', { name: 'Lists' }).getByRole('link')).toHaveText(['History', 'Files']);
  await page.goto(`${process.env.BASE_URL}/#tab=conflicts&scope=Photos`);
  await expect(list(page)).toContainText('No conflicts.');
  // And nothing to group.
  await page.goto(`${process.env.BASE_URL}/#tab=files&scope=Photos`);
  await expect(page.getByRole('checkbox', { name: 'Show deleted files' })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: 'Group conflicts' })).toHaveCount(0);
});

test('groups of the history open and close', { tag: '@server' }, async ({ page }) => {
  const now = Math.floor(Date.now() / 1000);
  const items = (from: number, to: number, time: number) =>
    Array.from({ length: to - from }, (_, i) => ({
      folder: 'Notes', path: `${from + i}.md`, kind: 'changed', time, from: '20240101-120000', to: 'live',
    }));
  await page.route('**/api/changes?*', (route) => {
    const first = !new URL(route.request().url()).searchParams.get('cursor');
    const older = [...items(200, 205, now), ...items(300, 303, now - 86_400)];
    return route.fulfill({ json: first ? { items: items(0, 200, now), next: 'older' } : { items: older, next: null } });
  });
  await page.reload();
  const groups = list(page).locator('summary');
  const links = list(page).getByRole('link', { name: /\.md/ });
  await expect(groups).toHaveText(/^today\s+200\+$/);

  // The rest is loaded when the end comes into view.
  await groups.first().click();
  await expect(groups).toHaveText([/^today\s+205$/, /^yesterday\s+3$/]);
  await expect(links).toHaveCount(0);
  await groups.last().click();
  await expect(links).toHaveCount(3);

  // The header stays in view, also when the group is closed from its end.
  await groups.first().click();
  await expect(links).toHaveCount(103);
  // More rows appear when scrolling.
  await links.nth(99).scrollIntoViewIfNeeded();
  await expect(links).toHaveCount(203);
  await links.nth(199).scrollIntoViewIfNeeded();
  await expect(links).toHaveCount(208);
  await links.nth(204).scrollIntoViewIfNeeded();
  await groups.first().click();
  await expect(links).toHaveCount(3);
  await expect(groups.first()).toBeInViewport();

  // A new scan loads as much as was there.
  const older = page.waitForRequest(/changes\?.*cursor=older/);
  await page.getByRole('button', { name: 'Rescan' }).click();
  await older;
  await expect(groups).toHaveText([/^today\s+205$/, /^yesterday\s+3$/]);
  await expect(links).toHaveCount(3);
});

test('the search can be cleared', async ({ page }) => {
  const box = page.getByRole('searchbox');
  const clear = page.getByRole('button', { name: 'Clear search' });
  await expect(clear).toHaveCount(0);
  await box.fill('eggs');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await clear.click();
  await expect(box).toHaveValue('');
  await expect(box).toBeFocused();
  await expect(clear).toHaveCount(0);
  await expect(list(page).locator('summary').first()).toBeVisible();
  // The next search starts with names again.
  await box.fill('eggs');
  await expect(page.getByRole('checkbox', { name: /Search inside/ })).not.toBeChecked();
});

test('the theme can be changed and is remembered', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  const background = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const [light, dark] = ['rgb(255, 255, 255)', 'rgb(22, 24, 27)'];
  const button = page.getByRole('button', { name: /^Theme/ });
  for (const [name, colour] of [['auto', light], ['light', light], ['dark', dark]] as const) {
    await expect(button).toHaveAccessibleName(`Theme: ${name}`);
    expect(await background()).toBe(colour);
    if (name !== 'dark') await button.click();
  }
  await page.reload();
  await expect(button).toHaveAccessibleName('Theme: dark');
  expect(await background()).toBe(dark);
  await button.click();
  await page.emulateMedia({ colorScheme: 'dark' });
  expect(await background()).toBe(dark);
});

test('the width of the list can be changed and is remembered', async ({ page, isMobile }) => {
  const splitter = page.getByRole('separator', { name: 'Width of the list' });
  await expect(splitter).toBeVisible({ visible: !isMobile });
  if (isMobile) return;
  const width = async () => Math.round((await list(page).boundingBox())!.width);
  const before = await width();
  const box = (await splitter.boundingBox())!;
  await page.mouse.move(box.x + 3, 300);
  await page.mouse.down();
  await page.mouse.move(500, 300, { steps: 5 });
  await page.mouse.up();
  await page.mouse.move(600, 300);
  expect(await width()).toBe(500);
  await splitter.press('ArrowLeft');
  await expect.poll(width).toBe(480);
  await page.reload();
  await expect.poll(width).toBe(480);
  await page.mouse.move(483, 300);
  await page.mouse.down();
  await page.mouse.move(0, 300, { steps: 5 });
  await page.mouse.up();
  expect(await width()).toBe(200);
  await splitter.dblclick();
  await expect.poll(width).toBe(before);
});

test('the options below the files share a line if they fit', async ({ page }) => {
  await page.goto(`${process.env.BASE_URL}/#tab=files&scope=Notes`);
  const top = async (name: string) => (await page.getByRole('checkbox', { name }).boundingBox())!.y;
  const apart = async () => (await top('Group conflicts')) - (await top('Show deleted files'));
  await expect(page.getByRole('checkbox', { name: 'Group conflicts' })).toBeVisible();
  await page.setViewportSize({ width: 1600, height: 800 });
  await expect.poll(apart).toBe(0);
  await page.setViewportSize({ width: 390, height: 800 });
  await expect.poll(apart).toBe(0);
  // The list is at its narrowest next to an open file.
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect.poll(apart).toBeGreaterThan(20);
});

test('deleted files are marked in the history', async ({ page }) => {
  await openGroups(page);
  await list(page).getByRole('link', { name: /^Old idea\.txt.*deleted/ }).click();
  await expect(detail(page)).toContainText('Maybe later.');
});

test('deleted files are marked in all folders', { tag: '@server' }, async ({ page }) => {
  await openGroups(page);
  await expect(list(page).getByRole('link', { name: 'deleted' })).toContainText(['Old idea.txt', 'index.html', 'Lease~final.txt']);
  await list(page).getByRole('link', { name: /Lease~final/ }).click();
  await expect(detail(page)).toContainText('Signed copy.');
});

test('search filters while typing and survives a reload', async ({ page }) => {
  await page.getByRole('searchbox').fill('crème');
  await expect(list(page).getByRole('link')).toHaveCount(1);
  await expect(list(page).locator('mark')).toHaveText('Crème');
  await page.reload();
  await expect(list(page).getByRole('link')).toContainText(['Crème brûlée.md']);
  await page.getByRole('searchbox').fill('RECIPES brû');
  await expect(list(page).locator('mark')).toHaveText(['brû', 'Recipes']);
  await page.getByRole('searchbox').fill('no such file');
  await expect(list(page)).toContainText('No file names match');
});

test('a search looks inside files and old versions only when asked', async ({ page }) => {
  const asked: string[] = [];
  page.on('request', (request) => request.url().includes('/api/matches?') && asked.push(request.url()));
  await page.getByRole('searchbox').fill('eggs');
  await expect(list(page)).toContainText('No file names match');
  expect(asked).toEqual([]);

  const inside = page.getByRole('checkbox', { name: 'Search inside files and old versions' });
  await inside.check();
  // Removed from the shopping list since, still in the recipe.
  const found = list(page).getByRole('link');
  await expect(found).toHaveCount(2);
  await expect(found.filter({ hasText: 'Shopping.md' })).toContainText(/- eggs\s+old version/);
  await expect(found.filter({ hasText: 'Crème brûlée.md' }).locator('mark')).toHaveText('eggs');
  await page.reload();
  await expect(inside).toBeChecked();
  // Opens the version that was found, not the current file.
  await found.filter({ hasText: 'Shopping.md' }).click();
  await expect(rows(page).filter({ hasText: '- eggs' })).toBeVisible();
  await expect(changes(page).locator('.found')).toHaveText('eggs');
});

test('a file found by its text opens at the line', { tag: '@server' }, async ({ page }) => {
  await page.getByRole('searchbox').fill('900 LINE');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await list(page).getByRole('link', { name: 'sync.log' }).click();
  const line = rows(page).filter({ hasText: /line 900$/ });
  await expect(line).toBeInViewport();
  await expect(line.locator('.found')).toHaveText(['line', '900']);
});

test('a line far down in a long file is shown', { tag: '@server' }, async ({ page }) => {
  await page.getByRole('searchbox').fill('started');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await list(page).getByRole('link', { name: 'sync.log' }).click();
  await expect(rows(page).filter({ hasText: /^6001started$/ })).toBeInViewport();
  await expect(changes(page)).toContainText('1,001 more lines');
});

test('every hit of a search inside files is shown', { tag: '@server' }, async ({ page, isMobile }) => {
  const line = (n: number) => rows(page).filter({ hasText: new RegExp(`line ${n}$`) });
  const hit = (n: number) => list(page).getByRole('link').filter({ has: page.getByText(`line ${n}`, { exact: true }) });
  const search = async (n: number) => {
    await page.getByRole('searchbox').fill(`line ${n}`);
    await hit(n).click();
    await expect(line(n)).toBeInViewport();
  };
  await page.getByRole('searchbox').fill('line');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await search(10);
  await search(4000);
  // Out of view, but only just: behind the bar at the top.
  await line(4000).evaluate((row) => {
    const main = row.closest('main')!;
    main.scrollTop += row.getBoundingClientRect().top - main.getBoundingClientRect().top + 30;
  });
  await search(3999);
  if (isMobile) return;

  // The same hit again, after the file was opened from its start.
  await versions(page).first().getByRole('link').click();
  await detail(page).evaluate((main) => main.scrollTo(0, 0));
  await expect(line(3999)).not.toBeInViewport();
  await hit(3999).click();
  await expect(line(3999)).toBeInViewport();
});

test('words that were searched stay in view in another version', { tag: '@server' }, async ({ page }) => {
  await page.getByRole('searchbox').fill('line 900');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await list(page).getByRole('link', { name: 'sync.log' }).click();
  await expect(rows(page).filter({ hasText: /line 900$/ })).toBeInViewport();
  const compared = changes(page).getByRole('combobox');
  await compared.selectOption({ index: 1 });
  await expect(changes(page).getByRole('radio', { name: 'Unified' })).toBeAttached();
  await compared.selectOption({ index: 0 });
  await expect(rows(page).filter({ hasText: /line 900$/ })).toBeInViewport();
});

test('a search inside files leaves out names', async ({ page }) => {
  await page.getByRole('searchbox').fill('old idea');
  await expect(list(page).getByRole('link')).toContainText(['Old idea.txt']);
  await expect(list(page).getByRole('link')).toHaveCount(1);
  const names: string[] = [];
  page.on('request', (request) => request.url().includes('/api/files?') && names.push(request.url()));
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await expect(list(page)).toContainText('No text file or old version contains “old idea”.');
  await expect(list(page).getByRole('link')).toHaveCount(0);
  await page.getByRole('searchbox').fill('maybe later');
  await expect(list(page).getByRole('link')).toContainText(['Old idea.txt']);
  await expect(list(page).getByRole('link')).toHaveCount(1);
  expect(names).toEqual([]);
});

test('a slow search shows its progress and can be stopped', { tag: '@server' }, async ({ page }) => {
  let portions = 0;
  await page.route('**/api/matches?*', async (route) => {
    portions++;
    await new Promise((done) => setTimeout(done, 200));
    await route.fulfill({ json: { matches: [], searched: portions * 1000, total: 50_000, next: `0:${portions}` } });
  });
  await page.getByRole('searchbox').fill('milk');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await expect(list(page).getByRole('progressbar')).toBeVisible();
  await expect(list(page)).toContainText(/\d,000 of 50,000 files searched/);
  await page.getByRole('checkbox', { name: /Search inside/ }).uncheck();
  await expect(list(page).getByRole('progressbar')).toHaveCount(0);
  const stopped = portions;
  await page.waitForTimeout(500);
  expect(portions).toBe(stopped);
});

test('one folder can be selected', { tag: '@server' }, async ({ page }) => {
  await page.getByRole('combobox', { name: 'Folder' }).selectOption('Photos');
  await expect(list(page).getByRole('link', { name: /Shopping/ })).toHaveCount(0);
  await openGroups(page);
  await expect(list(page).getByRole('link', { name: /logo\.svg/ })).toHaveCount(2);
});

test('a rescan finishes', async ({ page }) => {
  await page.getByRole('button', { name: 'Rescan' }).click();
  await expect(page.getByRole('button', { name: 'Rescan' })).toBeEnabled();
  await expect(list(page).getByRole('link', { name: 'Shopping.md' }).first()).toBeVisible();
});

test('a version can be compared with any other', async ({ page, isMobile }) => {
  await open(page, 'Notes', 'Shopping.md', isMobile ? '' : 'v=live');
  // The third entry is the version that introduced oat milk and coffee.
  await versions(page).nth(2).getByRole('link').click();
  await expect(rows(page).filter({ hasText: '−- milk' })).toBeVisible();
  await expect(rows(page).filter({ hasText: '+- oat milk' }).locator('mark')).toHaveText('oat ');

  const other = changes(page).getByRole('combobox', { name: 'compared with' });
  await other.selectOption({ label: 'Current file' });
  await expect(rows(page).filter({ hasText: '+- eggs' })).toBeVisible();
  await page.reload();
  await expect(rows(page).filter({ hasText: '+- eggs' })).toBeVisible();

  await other.selectOption({ label: 'nothing, show the text' });
  await expect(changes(page)).toContainText('6 lines');
  await expect(changes(page).locator('.add, .del')).toHaveCount(0);
});

test('unchanged lines can be expanded, and the layout is remembered', async ({ page }) => {
  await open(page, 'Notes', 'Packing list.md');
  await expect(changes(page)).toContainText('+2 −1');
  await expect(rows(page).filter({ hasText: 'Headphones' })).toHaveCount(0);
  await changes(page).getByRole('button', { name: /unchanged lines/ }).first().click();
  await expect(rows(page).filter({ hasText: 'Headphones' })).toHaveCount(1);
  await expect(changes(page).getByRole('button', { name: /unchanged line/ })).toHaveCount(0);

  await changes(page).getByRole('radio', { name: 'Side by side' }).check();
  const tickets = rows(page).filter({ hasText: 'Flight tickets' });
  await expect(tickets.getByRole('cell')).toHaveCount(4);
  await expect(tickets.getByRole('cell').nth(1)).toContainText('Train tickets');
  await page.reload();
  await expect(changes(page).getByRole('radio', { name: 'Side by side' })).toBeChecked();
});

test('expanding unchanged lines keeps the place', async ({ page, isMobile }) => {
  await page.setViewportSize({ width: isMobile ? 390 : 1280, height: 420 });
  await open(page, 'Notes', 'Packing list.md');
  const below = rows(page).filter({ hasText: 'the keys with Ana' });
  const gap = changes(page).getByRole('button', { name: /unchanged lines/ }).first();
  await gap.scrollIntoViewIfNeeded();
  const before = (await below.boundingBox())!.y;
  await gap.click();
  await expect(rows(page).filter({ hasText: 'Headphones' })).toHaveCount(1);
  await page.waitForTimeout(200);
  expect(Math.abs((await below.boundingBox())!.y - before)).toBeLessThan(3);
});

test('scrolling while unchanged lines are loaded is not undone', { tag: '@server' }, async ({ page, isMobile }) => {
  await page.setViewportSize({ width: isMobile ? 390 : 1280, height: 420 });
  await page.route('**/api/diff?*unchanged=true*', async (route) => {
    await new Promise((done) => setTimeout(done, 800));
    await route.continue();
  });
  await open(page, 'work/Projects', 'site/src/server.js');
  const greeting = rows(page).filter({ hasText: 'visitor' });
  await changes(page).getByRole('button', { name: /unchanged lines/ }).first().click();
  await detail(page).evaluate((main) => main.scrollBy(0, 40));
  const before = (await greeting.boundingBox())!.y;
  await expect(rows(page).filter({ hasText: "'Item 3'" })).toHaveCount(1);
  await page.waitForTimeout(200);
  expect(Math.abs((await greeting.boundingBox())!.y - before)).toBeLessThan(3);
});

test('a version far down in a long list is shown', { tag: '@server' }, async ({ page }) => {
  await page.route('**/api/versions?*', async (route) => {
    const answer = await (await route.fetch()).json();
    const [version] = answer.versions;
    const older = Array.from({ length: 150 }, (_, i) => ({ ...version, id: `20200101-000${String(i).padStart(3, '0')}` }));
    await route.fulfill({ json: { ...answer, versions: [...answer.versions, ...older] } });
  });
  const text = { encoding: 'UTF-8', line_endings: 'LF', final_newline: true };
  const hunks = [{ from: 1, to: 1, rows: [['+', 'new line']] }];
  const answer = { kind: 'text', identical: false, from: text, to: text, added: 1, removed: 0, lines: 1, limit: null, hunks, truncated: false, unchanged_fits: true };
  await page.route('**/api/diff?*', (route) => route.fulfill({ json: answer }));
  await open(page, 'Notes', 'Shopping.md', '');
  await versions(page).nth(120).getByRole('link').click();
  await expect(rows(page).filter({ hasText: 'new line' })).toBeInViewport();
});

test('of large files all is compared only when asked', { tag: '@server' }, async ({ page }) => {
  const text = { encoding: 'UTF-8', line_endings: 'LF', final_newline: true };
  await page.route('**/api/diff?*', async (route) => {
    const all = route.request().url().includes('large=true');
    if (all) await new Promise((done) => setTimeout(done, 500));
    const hunks = [{ from: 1, to: 1, rows: [['+', 'new'], ...(all ? [['+', 'far down']] : [])] }];
    const counts = { added: hunks[0]!.rows.length, removed: 0, lines: 9000, truncated: false, unchanged_fits: false };
    await route.fulfill({ json: { kind: 'text', identical: false, from: text, to: text, limit: all ? null : 2097152, hunks, ...counts } });
  });
  await open(page, 'Notes', 'Shopping.md');
  await expect(changes(page)).toContainText('Only the first 2.1 MB of each version are compared.');
  await expect(rows(page).filter({ hasText: 'far down' })).toHaveCount(0);
  await changes(page).getByRole('button', { name: 'Compare all' }).click();
  await expect(changes(page)).toContainText('Comparing all…');
  await expect(rows(page).filter({ hasText: 'far down' })).toBeVisible();
  await expect(changes(page)).not.toContainText('Only the first');
});

test('versions can be downloaded', async ({ page }) => {
  await open(page, 'Notes', 'Recipes/Crème brûlée.md');
  const download = page.waitForEvent('download');
  await changes(page).getByRole('link', { name: 'Download' }).click();
  expect((await download).suggestedFilename()).toBe('Crème brûlée.md');
});

test('pictures are shown, one version at a time', async ({ page, isMobile }) => {
  await open(page, 'Notes', 'Journal/2026/Garden.png');
  await expect(changes(page).getByRole('img', { name: 'Current file' })).toBeVisible();
  await expect(changes(page)).toContainText('480 × 300 pixels');
  await expect(changes(page).getByRole('combobox')).toHaveCount(0);
  await expect(changes(page).getByRole('link', { name: 'Download' })).toBeVisible();

  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();
  await versions(page).last().getByRole('link').click();
  await expect(changes(page).getByRole('img', { name: /^Written / })).toBeVisible();
  await expect(changes(page).getByRole('img')).toHaveCount(1);
});

test('files that cannot be shown are explained', { tag: '@server' }, async ({ page }) => {
  await open(page, 'work/Projects', 'site/app.wasm');
  await expect(changes(page)).toContainText('this is not a text file');
  await expect(changes(page).getByRole('link', { name: 'Download' })).toBeVisible();
  await open(page, 'Photos', 'Camera/IMG_2041.heic');
  await expect(changes(page)).toContainText('Your browser cannot show this picture.');
  await expect(changes(page).getByRole('link', { name: 'Download' })).toBeVisible();
  // The current file is empty, but the older version can be shown.
  await open(page, 'Photos', 'Camera/Scan.png');
  await expect(changes(page)).toContainText('Your browser cannot show this picture.');
  await open(page, 'Photos', 'Camera/Scan.png', '');
  await versions(page).last().getByRole('link').click();
  await expect(changes(page)).toContainText('480 × 300 pixels');
});

test('a picture is loaded again when it changes', { tag: '@server' }, async ({ page }) => {
  let written = 0;
  await page.route('**/api/versions?*', async (route) => {
    const response = await route.fetch();
    const file = await response.json();
    file.live.written += written;
    await route.fulfill({ response, json: file });
  });
  const loaded: string[] = [];
  page.on('request', (request) => request.url().includes('version=live') && loaded.push(request.url()));
  await open(page, 'Notes', 'Journal/2026/Garden.png');
  await expect(changes(page)).toContainText('480 × 300 pixels');
  expect(loaded).toHaveLength(1);
  written = 60;
  await page.getByRole('button', { name: 'Rescan' }).click();
  await expect.poll(() => loaded.length).toBe(2);
  // With the same address, Firefox and Safari would show the old picture.
  expect(loaded[1]).not.toBe(loaded[0]);
  await expect(changes(page)).toContainText('480 × 300 pixels');
});

test('switching files never mixes the two', { tag: '@server' }, async ({ page, isMobile }) => {
  test.skip(isMobile, 'a phone returns to the list in between');
  await open(page, 'Notes', 'Shopping.md');
  await expect(rows(page).first()).toBeVisible();
  // As slow as a disk that has to wake up.
  await page.route('**/api/versions?*', async (route) => {
    await new Promise((done) => setTimeout(done, 500));
    await route.continue();
  });
  const compared: string[] = [];
  page.on('request', (request) => request.url().includes('/api/diff?') && compared.push(request.url()));
  await openGroups(page);
  await list(page).getByRole('link', { name: 'logo.svg' }).first().click();
  await expect(detail(page).getByRole('heading', { name: 'logo.svg' })).toBeVisible();
  await expect(detail(page).getByRole('listitem')).toHaveCount(0);
  await expect(rows(page).filter({ hasText: 'orange' }).first()).toBeVisible();
  // It is loaded again if a scan ends just then.
  expect(new Set(compared).size).toBe(1);
});

test('a search closes the open file only where it covers the list', async ({ page, isMobile }) => {
  await open(page, 'Notes', 'Shopping.md');
  await expect(rows(page).first()).toBeVisible();
  await page.getByRole('searchbox').fill('books');
  await expect(list(page).getByRole('link')).toContainText(['Books to read.md']);
  await expect(list(page).getByRole('link')).toHaveCount(1);
  await expect(detail(page)).toBeVisible({ visible: !isMobile });
  if (!isMobile) return;
  await page.goBack();
  await expect(rows(page).first()).toBeVisible();
});

test('expanded lines can be collapsed again', async ({ page }) => {
  await open(page, 'Notes', 'Packing list.md');
  await changes(page).getByRole('button', { name: /unchanged lines/ }).first().click();
  await changes(page).getByRole('button', { name: 'Show only changes' }).click();
  await expect(changes(page).getByRole('button', { name: /unchanged lines/ }).first()).toBeVisible();
});

test('a change in a very long text stays visible', { tag: '@server' }, async ({ page }) => {
  await open(page, 'work/Projects', 'logs/sync.log');
  await expect(rows(page).filter({ hasText: 'started' })).toBeVisible();
  await expect(changes(page)).toContainText('5,997 unchanged lines');
  await expect(changes(page).getByRole('button', { name: /unchanged lines/ })).toHaveCount(0);
});

test('a long history is loaded only as far as needed', { tag: '@server' }, async ({ page }) => {
  let requests = 0;
  await page.route('**/api/changes?*', (route) => {
    const query = new URL(route.request().url()).searchParams;
    const [start, count] = [Number(query.get('cursor')), Number(query.get('limit'))];
    requests++;
    // Ten changes today, and after that a hundred per day.
    const time = (i: number) => Math.floor(Date.now() / 1000) - (i < 10 ? 0 : Math.ceil(i / 100) * 86_400);
    const items = Array.from({ length: count }, (_, i) => ({
      folder: 'Notes', path: `${start + i}.md`, kind: 'changed', time: time(start + i), from: '20240101-120000', to: 'live',
    }));
    return route.fulfill({ json: { items, next: String(start + count) } });
  });
  await page.reload();
  const last = list(page).locator('summary').last();
  await expect(last).toContainText('+');
  await page.waitForTimeout(700);
  expect(requests).toBeLessThan(10);

  // The last group goes on when it is open.
  const before = requests;
  await last.click();
  // Again until it works, as the rows are drawn some time after the click.
  await expect.poll(async () => {
    await list(page).evaluate((element) => element.scrollTo(0, element.scrollHeight));
    return requests;
  }).toBeGreaterThan(before);
});

test('closing a very long group shows what is older', { tag: '@server' }, async ({ page }) => {
  // The changes of today, and of two months long ago.
  const ends = [12_000, 12_400, 12_500];
  await page.route('**/api/changes?*', (route) => {
    const query = new URL(route.request().url()).searchParams;
    const [start, count] = [Number(query.get('cursor')), Number(query.get('limit'))];
    const time = (i: number) => Math.floor(Date.now() / 1000) - ends.findIndex((end) => i < end) * 400 * 86_400;
    const items = Array.from({ length: Math.min(count, ends[2]! - start) }, (_, i) => ({
      folder: 'Notes', path: `${start + i}.md`, kind: 'changed', time: time(start + i), from: '20240101-120000', to: 'live',
    }));
    return route.fulfill({ json: { items, next: start + count < ends[2]! ? String(start + count) : null } });
  });
  await page.reload();
  const groups = list(page).locator('summary');
  await expect(groups).toHaveText([/^today\s*100\+$/]);
  await groups.first().click();
  await expect(groups).toHaveText([/^today\s*12000$/, /\d{4}\s*400$/, /\d{4}\s*100$/]);
});

test('a lost answer during a scan is made up for', { tag: '@server' }, async ({ page }) => {
  await expect(page.getByText(/^Scanned/)).toBeAttached();
  let requests = 0;
  await page.route('**/api/status', async (route) => {
    requests++;
    if (requests === 2) return route.fulfill({ body: 'not what was expected' });
    const answer = await (await route.fetch()).json();
    return route.fulfill({ json: { ...answer, scanning: requests === 1 } });
  });
  await page.getByRole('button', { name: 'Rescan' }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Rescan' })).toBeEnabled({ timeout: 8000 });
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a repeated problem is shown', { tag: '@server' }, async ({ page }) => {
  const problem = 'Cannot read /nope: it does not exist';
  await page.route('**/api/status', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), problems: [problem, problem] } });
  });
  await page.reload();
  await expect(page.getByRole('alert')).toContainText(problem);
  await expect(list(page).getByRole('link', { name: 'Shopping.md' }).first()).toBeVisible();
});

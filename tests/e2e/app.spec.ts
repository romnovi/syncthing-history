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

// Tests tagged @server change what the server answers, so they cannot run on the demo.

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

test('files can be browsed by directory', async ({ page }) => {
  await page.getByRole('link', { name: 'Files', exact: true }).click();
  await list(page).getByRole('link', { name: /^work\/Projects/ }).click();
  await list(page).getByRole('link', { name: /^site/ }).click();
  await expect(list(page).getByRole('link', { name: /^\.env/ })).toContainText('1 version');
  await list(page).getByRole('link', { name: /^src/ }).click();
  await expect(list(page).getByRole('link', { name: /server\.js/ })).toBeVisible();
  await expect(list(page).getByRole('link', { name: /index\.html/ })).toHaveCount(0);
  const deleted = page.getByRole('checkbox', { name: 'Show deleted files' });
  await expect(deleted).not.toBeChecked();
  await deleted.check();
  await expect(list(page).getByRole('link', { name: /index\.html/ })).toContainText('deleted');
  await page.reload();
  await expect(deleted).toBeChecked();

  await page.getByRole('navigation', { name: 'Directory' }).getByRole('link', { name: 'work/Projects' }).click();
  await expect(list(page).getByRole('link', { name: /^site/ })).toContainText('4 files');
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

test('the page starts with the files, and the history is grouped by time', async ({ page }) => {
  await page.goto(process.env.BASE_URL!);
  const tabs = page.getByRole('navigation', { name: 'Lists' }).getByRole('link');
  await expect(tabs).toHaveText(['Files', 'History']);
  await expect(tabs.first()).toHaveAttribute('aria-current', 'page');
  await tabs.nth(1).click();
  const periods = list(page).getByRole('heading');
  await expect(periods.first()).toHaveText('today');
  await expect(periods.last()).toHaveText(/^(last week|this month|[A-Z][a-z]+( \d{4})?)$/);
});

test('groups of the history open and close', { tag: '@server' }, async ({ page }) => {
  const now = Math.floor(Date.now() / 1000);
  const items = (from: number, to: number, time: number) =>
    Array.from({ length: to - from }, (_, i) => ({
      folder: 'Notes', path: `${from + i}.md`, change: 'changed', time, id: '20240101-120000', next: 'live',
    }));
  await page.route('**/api/recent?*', (route) => {
    const first = !new URL(route.request().url()).searchParams.get('before');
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
  const older = page.waitForRequest(/recent\?.*before=older/);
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
  await splitter.dblclick();
  await expect.poll(width).toBe(before);
});

test('deleted files are marked in the history', async ({ page }) => {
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
  page.on('request', (request) => request.url().includes('/api/search/text?') && asked.push(request.url()));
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

test('a file found by its text opens at the line', async ({ page }) => {
  await page.getByRole('searchbox').fill('900 LINE');
  await page.getByRole('checkbox', { name: /Search inside/ }).check();
  await list(page).getByRole('link', { name: 'sync.log' }).click();
  const line = rows(page).filter({ hasText: /line 900$/ });
  await expect(line).toBeInViewport();
  await expect(line.locator('.found')).toHaveText(['line', '900']);
});

test('a search inside files leaves out names', async ({ page }) => {
  await page.getByRole('searchbox').fill('old idea');
  await expect(list(page).getByRole('link')).toContainText(['Old idea.txt']);
  await expect(list(page).getByRole('link')).toHaveCount(1);
  const names: string[] = [];
  page.on('request', (request) => request.url().includes('/api/search?') && names.push(request.url()));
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
  await page.route('**/api/search/text?*', async (route) => {
    portions++;
    await new Promise((done) => setTimeout(done, 200));
    await route.fulfill({ json: { files: [], searched: portions * 1000, total: 50_000, next: `0:${portions}` } });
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

test('one folder can be selected', async ({ page }) => {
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
  await open(page, 'work/Projects', 'site/src/server.js');
  await expect(changes(page)).toContainText('+2 −1');
  await expect(rows(page).filter({ hasText: 'Item 3' })).toHaveCount(0);
  await changes(page).getByRole('button', { name: /unchanged lines/ }).first().click();
  await expect(rows(page).filter({ hasText: "'Item 3'" })).toHaveCount(1);
  await expect(changes(page).getByRole('button', { name: /unchanged line/ })).toHaveCount(0);

  await changes(page).getByRole('radio', { name: 'Side by side' }).check();
  const greeting = rows(page).filter({ hasText: 'visitor' });
  await expect(greeting.getByRole('cell')).toHaveCount(4);
  await expect(greeting.getByRole('cell').nth(1)).toContainText("'Hello'");
  await page.reload();
  await expect(changes(page).getByRole('radio', { name: 'Side by side' })).toBeChecked();
});

test('versions can be downloaded', async ({ page }) => {
  await open(page, 'Notes', 'Recipes/Crème brûlée.md');
  const download = page.waitForEvent('download');
  await changes(page).getByRole('link', { name: 'Download' }).click();
  expect((await download).suggestedFilename()).toBe('Crème brûlée.md');
});

test('files that are not text are explained', async ({ page }) => {
  await open(page, 'Photos', 'pixel.png');
  await expect(changes(page)).toContainText('this is not a text file');
  await expect(changes(page).getByRole('link', { name: 'Download' })).toBeVisible();
});

test('switching files never mixes the two', { tag: '@server' }, async ({ page, isMobile }) => {
  test.skip(isMobile, 'a phone returns to the list in between');
  await open(page, 'Notes', 'Shopping.md');
  await expect(rows(page).first()).toBeVisible();
  // As slow as a disk that has to wake up.
  await page.route('**/api/history?*', async (route) => {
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
  expect(compared).toHaveLength(1);
});

test('a search closes the open file only where it covers the list', async ({ page, isMobile }) => {
  await open(page, 'Notes', 'Shopping.md');
  await expect(rows(page).first()).toBeVisible();
  await page.getByRole('searchbox').fill('logo');
  await expect(list(page).getByRole('link')).toContainText(['logo.svg']);
  await expect(list(page).getByRole('link')).toHaveCount(1);
  await expect(detail(page)).toBeVisible({ visible: !isMobile });
  if (!isMobile) return;
  await page.goBack();
  await expect(rows(page).first()).toBeVisible();
});

test('expanded lines can be collapsed again', async ({ page }) => {
  await open(page, 'work/Projects', 'site/src/server.js');
  await changes(page).getByRole('button', { name: /unchanged lines/ }).first().click();
  await changes(page).getByRole('button', { name: 'Show only changes' }).click();
  await expect(changes(page).getByRole('button', { name: /unchanged lines/ }).first()).toBeVisible();
});

test('a change in a very long text stays visible', async ({ page }) => {
  await open(page, 'work/Projects', 'logs/sync.log');
  await expect(rows(page).filter({ hasText: 'started' })).toBeVisible();
  await expect(changes(page)).toContainText('5,997 unchanged lines');
  await expect(changes(page).getByRole('button', { name: /unchanged lines/ })).toHaveCount(0);
});

test('a repeated problem is shown', { tag: '@server' }, async ({ page }) => {
  const problem = 'Cannot read /nope: it does not exist';
  await page.route('**/api/folders', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), problems: [problem, problem] } });
  });
  await page.reload();
  await expect(page.getByRole('alert')).toContainText(problem);
  await expect(list(page).getByRole('link', { name: 'Shopping.md' }).first()).toBeVisible();
});

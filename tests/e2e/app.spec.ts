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

const list = (page: Page) => page.getByRole('region', { name: 'Files' });
const detail = (page: Page) => page.getByRole('main');
const versions = (page: Page) => detail(page).getByRole('listitem');
const changes = (page: Page) => detail(page).getByRole('region', { name: 'Changes' });
const rows = (page: Page) => changes(page).getByRole('row');

/** Opens a file directly, showing one of its versions. */
const open = (page: Page, folder: string, path: string, more = 'v=live') =>
  page.goto(`${process.env.BASE_URL}/#${new URLSearchParams({ folder, path })}&${more}`);

test.beforeEach(async ({ page }) => {
  await page.goto(process.env.BASE_URL!);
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
  await expect(list(page).getByRole('link', { name: /index\.html/ })).toContainText('deleted');

  await page.getByRole('navigation', { name: 'Directory' }).getByRole('link', { name: 'work/Projects' }).click();
  await expect(list(page).getByRole('link', { name: /^site/ })).toContainText('4 files');
});

test('new files are listed as added', async ({ page, isMobile }) => {
  const added = list(page).getByRole('link', { name: 'Books to read.md' });
  await expect(added).toHaveCount(1);
  await expect(added).toContainText('added');
  await added.click();
  await expect(changes(page)).toContainText('The Left Hand of Darkness');
  if (isMobile) await page.getByRole('link', { name: 'All versions' }).click();
  await expect(detail(page).getByRole('region', { name: 'Versions' })).toContainText('Added ');
  await expect(versions(page)).toHaveCount(1);

  await page.getByRole('searchbox').fill('books');
  await expect(list(page).getByRole('link')).toContainText([/Books to read\.md.*added /]);
});

test('deleted files are listed on their own', async ({ page }) => {
  await page.getByRole('link', { name: 'Deleted', exact: true }).click();
  await expect(list(page).getByRole('link')).toContainText(['Recent', 'Files', 'Deleted', 'Old idea.txt', 'index.html', 'Lease~final.txt']);
  await list(page).getByRole('link', { name: /Lease~final/ }).click();
  await expect(detail(page)).toContainText('Signed copy.');
});

test('search filters while typing and survives a reload', async ({ page }) => {
  await page.getByRole('searchbox').fill('crème');
  await expect(list(page).getByRole('link')).toHaveCount(1);
  await page.reload();
  await expect(list(page).getByRole('link')).toContainText(['Crème brûlée.md']);
  await page.getByRole('searchbox').fill('no such file');
  await expect(list(page)).toContainText('No files match');
});

test('one folder can be selected', async ({ page }) => {
  await page.getByRole('combobox', { name: 'Folder' }).selectOption('Photos');
  await expect(list(page).getByRole('link', { name: /logo\.svg/ })).toHaveCount(2);
  await expect(list(page).getByRole('link', { name: /Shopping/ })).toHaveCount(0);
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

test('switching files never mixes the two', async ({ page, isMobile }) => {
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

test('a repeated problem is shown', async ({ page }) => {
  const problem = 'Cannot read /nope: it does not exist';
  await page.route('**/api/folders', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), problems: [problem, problem] } });
  });
  await page.reload();
  await expect(page.getByRole('alert')).toContainText(problem);
  await expect(list(page).getByRole('link', { name: 'Shopping.md' }).first()).toBeVisible();
});

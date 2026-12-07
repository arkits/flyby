/* Stubs for the Win32 calls made by the original back ends (screensaver and
   standalone window app), a deterministic clock/rand, frame capture in
   BitBlt, and scripted key presses.  The per-program main() lives in
   ref_scsv.c / ref_app.c.

   Environment:
     REF_W, REF_H     screen (client) size; the original makes a (W+1)x(H+1) DIB
     REF_SEED         value handed to srand()
     REF_STEP_MS      clock() advance per call, in milliseconds
     REF_FRAMES       frame (BiSwapBuffers call) to capture
     REF_OUT          output .ppm path
     REF_TIFF         app only: file name the save dialog returns for the T key
     REF_KEYS         app only: "F:VK,F:VK,..." delivers WM_KEYDOWN VK in the
                      BiUpdateDevice call that follows the F-th frame
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "windows.h"
#include "scrnsave.h"

char szAppName[40];
HINSTANCE hMainInstance;

int refW = 640, refH = 480, refFrames = 1, refStep = 16;
unsigned refSeed = 1;
const char *refOut = "ref.ppm";

static unsigned char *dibBits;
static int dibW, dibH, dibBpp;
int frameCount;

int envi(const char *n, int d) { const char *v = getenv(n); return v ? atoi(v) : d; }

/* ---- Microsoft CRT rand ---- */
static unsigned holdrand = 1;
void ms_srand(unsigned s) { (void)s; holdrand = refSeed; }
int ms_rand(void) { holdrand = holdrand * 214013u + 2531011u; return (int)((holdrand >> 16) & 0x7fff); }

/* ---- deterministic clock(): advances refStep ms per call ---- */
static long clockCalls;
clock_t ref_clock(void) { clockCalls++; return (clock_t)(clockCalls * refStep * (CLOCKS_PER_SEC / 1000)); }

/* ---- hotas / screensaver library stubs ---- */
void HtInitialize(void) {}
int HtMessageBox(char *msg, char *cap) { fprintf(stderr, "HtMessageBox: %s\n", msg); return 0; }
/* The T key's "TIFF FILE NAME" dialog: REF_TIFF is the answer (unset =
   Cancel). */
int HtSaveFileDialog(char *fn, char *t, char *d, char *e)
{
	const char *ans = getenv("REF_TIFF");
	if (ans == NULL) return 0;
	strcpy(fn, ans);
	return 1;
}
LRESULT DefScreenSaverProc(HWND w, UINT m, WPARAM wp, LPARAM lp) { return 0; }

/* ---- GDI / USER stubs ---- */
int MessageBox(HWND w, const char *m, const char *c, UINT t) { fprintf(stderr, "MessageBox: %s\n", m); return 0; }
HGDIOBJ GetStockObject(int i) { return (HGDIOBJ)1; }
int GetClientRect(HWND w, RECT *r) { r->left = 0; r->top = 0; r->right = refW; r->bottom = refH; return 1; }
int GetWindowRect(HWND w, RECT *r) { r->left = 0; r->top = 0; r->right = refW; r->bottom = refH; return 1; }
int FillRect(HDC dc, const RECT *r, HBRUSH b) { return 1; }
BOOL DeleteObject(HGDIOBJ o) { return 1; }
HANDLE CreateThread(void *a, size_t s, LPTHREAD_START_ROUTINE f, void *p, DWORD fl, int *id) { return NULL; }
BOOL SetThreadPriority(HANDLE t, int p) { return 1; }
BOOL TerminateThread(HANDLE t, DWORD c) { return 1; }
HDC GetDC(HWND w) { return (HDC)1; }
int ReleaseDC(HWND w, HDC dc) { return 1; }
int SetBkMode(HDC dc, int m) { return 0; }
int SetPolyFillMode(HDC dc, int m) { return 0; }
HPALETTE SelectPalette(HDC dc, HPALETTE p, BOOL b) { return p; }
UINT RealizePalette(HDC dc) { return 0; }
HPALETTE CreateHalftonePalette(HDC dc) { return (HPALETTE)1; }
UINT GetPaletteEntries(HPALETTE p, UINT s, UINT n, PALETTEENTRY *e) { memset(e, 0, sizeof(PALETTEENTRY) * n); return 20; }
HPALETTE CreatePalette(const LOGPALETTE *l) { return (HPALETTE)1; }
HPEN CreatePen(int s, int w, COLORREF c) { return (HPEN)1; }
HGDIOBJ SelectObject(HDC dc, HGDIOBJ o) { return o; }
/* Scripted WM_KEYDOWN delivery (REF_KEYS). */
static int keyFrame[256], keyVk[256], nKeys = -1, keyNext;
static void loadKeys(void)
{
	const char *s = getenv("REF_KEYS");
	nKeys = 0;
	while (s && *s && nKeys < 256) {
		keyFrame[nKeys] = atoi(s);
		s = strchr(s, ':');
		if (!s) break;
		keyVk[nKeys++] = atoi(++s);
		s = strchr(s, ',');
		if (s) s++;
	}
}
BOOL PeekMessage(MSG *m, HWND w, UINT a, UINT b, UINT r)
{
	if (nKeys < 0) loadKeys();
	if (keyNext < nKeys && keyFrame[keyNext] <= frameCount) {
		m->hwnd = w; m->message = WM_KEYDOWN; m->wParam = keyVk[keyNext]; m->lParam = 0;
		keyNext++;
		return 1;
	}
	return 0;
}
BOOL TranslateMessage(const MSG *m) { return 0; }
LRESULT DispatchMessage(const MSG *m) { return 0; }
BOOL GetKeyboardState(BYTE *k) { memset(k, 0, 256); return 1; }
BOOL GetCursorPos(POINT *p) { p->x = 0; p->y = 0; return 1; }
BOOL ScreenToClient(HWND w, POINT *p) { return 1; }
COLORREF SetTextColor(HDC dc, COLORREF c) { return 0; }
BOOL TextOut(HDC dc, int x, int y, const char *s, int n) { return 1; }
int GetDeviceCaps(HDC dc, int i) { return i == BITSPIXEL ? 32 : 0; }
HDC CreateCompatibleDC(HDC dc) { return (HDC)1; }
BOOL DeleteDC(HDC dc) { return 1; }
BOOL PatBlt(HDC dc, int x, int y, int w, int h, DWORD rop) { return 1; }
UINT waveOutGetNumDevs(void) { return 0; }
UINT waveOutGetVolume(HWAVEOUT h, DWORD *v) { return 0; }
UINT waveOutSetVolume(HWAVEOUT h, DWORD v) { return 0; }

HBITMAP CreateDIBSection(HDC dc, const BITMAPINFO *b, UINT u, void **bits, HANDLE h, DWORD o)
{
	int stride;
	dibW = b->bmiHeader.biWidth;
	dibH = b->bmiHeader.biHeight < 0 ? -b->bmiHeader.biHeight : b->bmiHeader.biHeight;
	dibBpp = b->bmiHeader.biBitCount;
	stride = ((dibW + 3) / 4) * 4 * dibBpp / 8;
	dibBits = (unsigned char *)calloc((size_t)stride * dibH, 1);
	*bits = dibBits;
	return (HBITMAP)dibBits;
}

/* Back ends without a DIB (OpenGL) install their own capture here. */
void (*refDumpHook)(void) = NULL;

/* Write the DIB's top-left refW x refH as a PPM. */
void refDump(void)
{
	if (refDumpHook) {
		refDumpHook();
		return;
	}
	{
		int stride = ((dibW + 3) / 4) * 4 * dibBpp / 8, i, j;
		FILE *fp = fopen(refOut, "wb");
		fprintf(fp, "P6\n%d %d\n255\n", refW, refH);
		for (j = 0; j < refH; j++) {
			unsigned short *row = (unsigned short *)(dibBits + (size_t)stride * j);
			for (i = 0; i < refW; i++) {
				unsigned c = row[i];
				unsigned char px[3] = { (unsigned char)(((c >> 10) & 31) << 3),
				                        (unsigned char)(((c >> 5) & 31) << 3),
				                        (unsigned char)((c & 31) << 3) };
				fwrite(px, 1, 3, fp);
			}
		}
		fclose(fp);
		printf("wrote %s: %d frames\n", refOut, frameCount);
	}
}

/* BiSwapBuffers ends in BitBlt: capture the requested frame from the DIB. */
BOOL BitBlt(HDC d, int x, int y, int w, int h, HDC s, int sx, int sy, DWORD rop)
{
	frameCount++;
	if (frameCount >= refFrames) {
		refDump();
		exit(0);
	}
	return 1;
}


/* ---- additional stubs used by the standalone app back end ---- */
static WNDPROC appWndProc;
HINSTANCE GetModuleHandle(LPCSTR n) { return (HINSTANCE)1; }
HWND CreateWindow(LPCSTR c, LPCSTR n, DWORD st, int x, int y, int w, int h, HWND p, HMENU m, HINSTANCE i, void *q) { return (HWND)2; }
HICON LoadIcon(HINSTANCE i, LPCSTR n) { return (HICON)1; }
HCURSOR LoadCursor(HINSTANCE i, LPCSTR n) { return (HCURSOR)1; }
WORD RegisterClass(const WNDCLASS *c) { appWndProc = c->lpfnWndProc; return 1; }
int GetSystemMetrics(int i) { return i == SM_CXSCREEN ? 1920 : 1080; }
BOOL AdjustWindowRect(RECT *r, DWORD style, BOOL menu) { return 1; }
HMENU GetSystemMenu(HWND w, BOOL revert) { return (HMENU)1; }
BOOL AppendMenu(HMENU m, UINT f, UINT id, LPCSTR s) { return 1; }
DWORD CheckMenuItem(HMENU m, UINT id, UINT f) { return 0; }
BOOL IsDialogMessage(HWND w, MSG *m) { return 0; }
LRESULT DefWindowProc(HWND w, UINT m, WPARAM wp, LPARAM lp) { return 0; }
void PostQuitMessage(int c) {}
BOOL RedrawWindow(HWND w, const RECT *r, void *rgn, UINT f) { return 1; }
DWORD GetModuleFileName(HINSTANCE i, char *buf, DWORD n) { strncpy(buf, "FLYBY2.exe", n); return 10; }
int GetObject(HGDIOBJ o, int n, void *buf) { return 0; }
int MulDiv(int a, int b, int c) { return (int)(((int64_t)a * b) / c); }
UINT SetTextAlign(HDC dc, UINT a) { return 0; }

/* After the window is shown, deliver WM_SIZE for the requested client size
   (as if the user had resized the 640x480 window before the first frame). */
BOOL ShowWindow(HWND w, int cmd)
{
	if (cmd == SW_SHOWNORMAL && appWndProc && (refW != 640 || refH != 480)) {
		appWndProc(w, WM_SIZE, 0, (LPARAM)((refW & 0xffff) | ((refH & 0xffff) << 16)));
	}
	return 1;
}

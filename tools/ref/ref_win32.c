/* Stubs for the Win32 calls made by the original screensaver back end, a
   deterministic clock/rand, and a main() that drives the original program.

   Environment:
     REF_W, REF_H     screen (client) size; the original makes a (W+1)x(H+1) DIB
     REF_SEED         value handed to srand()
     REF_STEP_MS      clock() advance per call, in milliseconds
     REF_FRAMES       frame (BiSwapBuffers call) to capture
     REF_OUT          output .ppm path
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "windows.h"
#include "scrnsave.h"

char szAppName[40];
HINSTANCE hMainInstance;

static int refW = 640, refH = 480, refFrames = 1, refStep = 16;
static unsigned refSeed = 1;
static const char *refOut = "ref.ppm";

static unsigned char *dibBits;
static int dibW, dibH, dibBpp;
static int frameCount;

static int envi(const char *n, int d) { const char *v = getenv(n); return v ? atoi(v) : d; }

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
int HtSaveFileDialog(char *fn, char *t, char *d, char *e) { return 0; }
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
BOOL PeekMessage(MSG *m, HWND w, UINT a, UINT b, UINT r) { return 0; }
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

/* BiSwapBuffers ends in BitBlt: capture the requested frame from the DIB. */
BOOL BitBlt(HDC d, int x, int y, int w, int h, HDC s, int sx, int sy, DWORD rop)
{
	frameCount++;
	if (frameCount >= refFrames) {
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
		exit(0);
	}
	return 1;
}

LRESULT CALLBACK ScreenSaverProc(HWND w, UINT msg, WPARAM wPara, LPARAM lPara);
extern int ScSvInitialize(void);
extern int ScSvMain(void);

int main(void)
{
	refW = envi("REF_W", 640);
	refH = envi("REF_H", 480);
	refFrames = envi("REF_FRAMES", 1);
	refStep = envi("REF_STEP_MS", 16);
	refSeed = (unsigned)envi("REF_SEED", 1);
	if (getenv("REF_OUT")) refOut = getenv("REF_OUT");

	ScreenSaverProc((HWND)1, WM_CREATE, 0, 0); /* BiOpenWindowForScreenSaver */
	ScSvInitialize();
	ScSvMain();                                 /* runs until BitBlt exits */
	return 0;
}

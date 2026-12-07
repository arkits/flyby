/* Minimal Win32 surface so the original screensaver back end
   (impulse/src/winscsv/iwinscsv.c, iwildcat.c, iwcpolyg.c) and flyby2_s.c
   compile unmodified on a POSIX host.  GDI calls are stubbed in
   ref_win32.c; the DIB section is plain memory. */
#ifndef REF_WINDOWS_H
#define REF_WINDOWS_H
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef int BOOL;
typedef unsigned char BYTE;
typedef unsigned short WORD;
typedef unsigned int DWORD;
typedef unsigned int UINT;
typedef intptr_t WPARAM;
typedef intptr_t LPARAM;
typedef intptr_t LRESULT;
typedef long LONG;
typedef void *HANDLE;
typedef void *HWND;
typedef void *HDC;
typedef void *HBITMAP;
typedef void *HPALETTE;
typedef void *HBRUSH;
typedef void *HPEN;
typedef void *HFONT;
typedef void *HMENU;
typedef void *HINSTANCE;
typedef void *HGDIOBJ;
typedef void *HWAVEOUT;
typedef const char *LPCSTR;
typedef BYTE *LPBYTE;
typedef DWORD COLORREF;
typedef DWORD (*LPTHREAD_START_ROUTINE)(void *);

#define WINAPI
#define CALLBACK
#define FALSE 0
#define TRUE 1

typedef struct { LONG left, top, right, bottom; } RECT;
typedef struct { LONG x, y; } POINT;
typedef struct { HWND hwnd; UINT message; WPARAM wParam; LPARAM lParam; } MSG;
typedef struct { BYTE peRed, peGreen, peBlue, peFlags; } PALETTEENTRY;
typedef struct { WORD palVersion; WORD palNumEntries; PALETTEENTRY palPalEntry[1]; } LOGPALETTE;
typedef struct { BYTE rgbBlue, rgbGreen, rgbRed, rgbReserved; } RGBQUAD;
typedef struct {
	DWORD biSize; LONG biWidth; LONG biHeight; WORD biPlanes; WORD biBitCount;
	DWORD biCompression; DWORD biSizeImage; LONG biXPelsPerMeter; LONG biYPelsPerMeter;
	DWORD biClrUsed; DWORD biClrImportant;
} BITMAPINFOHEADER;
typedef struct { BITMAPINFOHEADER bmiHeader; RGBQUAD bmiColors[1]; } BITMAPINFO;

#define BI_RGB 0
#define DIB_RGB_COLORS 0
#define BITSPIXEL 12
#define BLACKNESS 0x42
#define SRCCOPY 0xCC0020
#define TRANSPARENT 1
#define ALTERNATE 1
#define PS_SOLID 0
#define BLACK_BRUSH 4
#define NULL_BRUSH 5
#define SYSTEM_FIXED_FONT 16
#define MB_APPLMODAL 0
#define PM_REMOVE 1
#define WM_CREATE 0x0001
#define WM_DESTROY 0x0002
#define WM_ERASEBKGND 0x0014
#define WM_KEYDOWN 0x0100
#define STANDARD_RIGHTS_REQUIRED 0x000F0000
#define THREAD_PRIORITY_BELOW_NORMAL (-1)

#define VK_BACK 0x08
#define VK_TAB 0x09
#define VK_RETURN 0x0D
#define VK_SHIFT 0x10
#define VK_CONTROL 0x11
#define VK_ESCAPE 0x1B
#define VK_SPACE 0x20
#define VK_END 0x23
#define VK_HOME 0x24
#define VK_LEFT 0x25
#define VK_UP 0x26
#define VK_RIGHT 0x27
#define VK_DOWN 0x28
#define VK_DELETE 0x2E
#define VK_F1 0x70
#define VK_F2 0x71
#define VK_F3 0x72
#define VK_F4 0x73
#define VK_F5 0x74
#define VK_F6 0x75
#define VK_F7 0x76
#define VK_F8 0x77
#define VK_F9 0x78
#define VK_F10 0x79

#define RGB(r,g,b) ((COLORREF)(((BYTE)(r)|((WORD)((BYTE)(g))<<8))|(((DWORD)(BYTE)(b))<<16)))
#define LOWORD(l) ((WORD)((uintptr_t)(l) & 0xffff))
#define HIWORD(l) ((WORD)(((uintptr_t)(l) >> 16) & 0xffff))

int MessageBox(HWND w, const char *msg, const char *cap, UINT t);
HGDIOBJ GetStockObject(int i);
int GetClientRect(HWND w, RECT *r);
int GetWindowRect(HWND w, RECT *r);
int FillRect(HDC dc, const RECT *r, HBRUSH b);
BOOL DeleteObject(HGDIOBJ o);
HANDLE CreateThread(void *a, size_t s, LPTHREAD_START_ROUTINE f, void *p, DWORD fl, int *id);
BOOL SetThreadPriority(HANDLE t, int p);
BOOL TerminateThread(HANDLE t, DWORD c);
HDC GetDC(HWND w);
int ReleaseDC(HWND w, HDC dc);
int SetBkMode(HDC dc, int m);
int SetPolyFillMode(HDC dc, int m);
HPALETTE SelectPalette(HDC dc, HPALETTE p, BOOL b);
UINT RealizePalette(HDC dc);
HPALETTE CreateHalftonePalette(HDC dc);
UINT GetPaletteEntries(HPALETTE p, UINT s, UINT n, PALETTEENTRY *e);
HPALETTE CreatePalette(const LOGPALETTE *l);
BOOL BitBlt(HDC d, int x, int y, int w, int h, HDC s, int sx, int sy, DWORD rop);
HPEN CreatePen(int s, int w, COLORREF c);
HGDIOBJ SelectObject(HDC dc, HGDIOBJ o);
BOOL PeekMessage(MSG *m, HWND w, UINT a, UINT b, UINT r);
BOOL TranslateMessage(const MSG *m);
LRESULT DispatchMessage(const MSG *m);
BOOL GetKeyboardState(BYTE *k);
BOOL GetCursorPos(POINT *p);
BOOL ScreenToClient(HWND w, POINT *p);
COLORREF SetTextColor(HDC dc, COLORREF c);
BOOL TextOut(HDC dc, int x, int y, const char *s, int n);
int GetDeviceCaps(HDC dc, int i);
HDC CreateCompatibleDC(HDC dc);
BOOL DeleteDC(HDC dc);
HBITMAP CreateDIBSection(HDC dc, const BITMAPINFO *b, UINT u, void **bits, HANDLE h, DWORD o);
BOOL PatBlt(HDC dc, int x, int y, int w, int h, DWORD rop);
UINT waveOutGetNumDevs(void);
UINT waveOutGetVolume(HWAVEOUT h, DWORD *v);
UINT waveOutSetVolume(HWAVEOUT h, DWORD v);
/* ---- additions for the standalone app back end (win32dib/iwinapi.c) ---- */
typedef char *LPSTR;
typedef LOGPALETTE *LPLOGPALETTE;
typedef LRESULT (*WNDPROC)(HWND, UINT, WPARAM, LPARAM);
typedef void *HICON;
typedef void *HCURSOR;
typedef struct {
	UINT style; WNDPROC lpfnWndProc; int cbClsExtra; int cbWndExtra; HINSTANCE hInstance;
	HICON hIcon; HCURSOR hCursor; HBRUSH hbrBackground; LPCSTR lpszMenuName; LPCSTR lpszClassName;
} WNDCLASS;
typedef struct { LONG lfHeight; LONG lfWidth; char pad[84]; } LOGFONT;
#define PASCAL
#define CS_OWNDC 0x20
#define CS_BYTEALIGNWINDOW 0x2000
#define WHITE_BRUSH 0
#define IDI_APPLICATION ((LPCSTR)32512)
#define IDC_ARROW ((LPCSTR)32512)
#define SM_CXSCREEN 0
#define SM_CYSCREEN 1
#define WS_OVERLAPPEDWINDOW 0x00CF0000
#define WS_CLIPSIBLINGS 0x04000000
#define WS_CLIPCHILDREN 0x02000000
#define MF_STRING 0
#define MF_CHECKED 8
#define MF_UNCHECKED 0
#define SW_HIDE 0
#define SW_SHOWNORMAL 1
#define MK_LBUTTON 1
#define MK_RBUTTON 2
#define WM_SIZE 0x0005
#define WM_PAINT 0x000F
#define WM_CLOSE 0x0010
#define WM_QUERYNEWPALETTE 0x030F
#define WM_PALETTECHANGED 0x0311
#define WM_MOUSEMOVE 0x0200
#define WM_LBUTTONDOWN 0x0201
#define WM_LBUTTONUP 0x0202
#define WM_RBUTTONDOWN 0x0204
#define WM_RBUTTONUP 0x0205
#define WM_SYSCOMMAND 0x0112
#define MB_OK 0
#define MB_YESNO 4
#define IDYES 6
#define RDW_INTERNALPAINT 2
#define LOGPIXELSY 90
#define TA_LEFT 0
#define TA_BASELINE 24
#define VK_PRIOR 0x21
#define VK_NEXT 0x22
#define VK_INSERT 0x2D
#define VK_NUMPAD0 0x60
#define VK_NUMPAD1 0x61
#define VK_NUMPAD2 0x62
#define VK_NUMPAD3 0x63
#define VK_NUMPAD4 0x64
#define VK_NUMPAD5 0x65
#define VK_NUMPAD6 0x66
#define VK_NUMPAD7 0x67
#define VK_NUMPAD8 0x68
#define VK_NUMPAD9 0x69
#define VK_MULTIPLY 0x6A
#define VK_ADD 0x6B
#define VK_SUBTRACT 0x6D
#define VK_DECIMAL 0x6E
#define VK_DIVIDE 0x6F
HINSTANCE GetModuleHandle(LPCSTR n);
HWND CreateWindow(LPCSTR cls, LPCSTR name, DWORD style, int x, int y, int w, int h, HWND parent, HMENU menu, HINSTANCE inst, void *p);
HICON LoadIcon(HINSTANCE i, LPCSTR n);
HCURSOR LoadCursor(HINSTANCE i, LPCSTR n);
WORD RegisterClass(const WNDCLASS *c);
int GetSystemMetrics(int i);
BOOL AdjustWindowRect(RECT *r, DWORD style, BOOL menu);
HMENU GetSystemMenu(HWND w, BOOL revert);
BOOL AppendMenu(HMENU m, UINT f, UINT id, LPCSTR s);
DWORD CheckMenuItem(HMENU m, UINT id, UINT f);
BOOL ShowWindow(HWND w, int cmd);
BOOL IsDialogMessage(HWND w, MSG *m);
LRESULT DefWindowProc(HWND w, UINT m, WPARAM wp, LPARAM lp);
void PostQuitMessage(int c);
BOOL RedrawWindow(HWND w, const RECT *r, void *rgn, UINT f);
DWORD GetModuleFileName(HINSTANCE i, char *buf, DWORD n);
int GetObject(HGDIOBJ o, int n, void *buf);
int MulDiv(int a, int b, int c);
UINT SetTextAlign(HDC dc, UINT a);
#endif

/* main() for the screensaver reference (flyby2_s.c + winscsv back end). */
#include <stdlib.h>
#include "windows.h"

extern int refW, refH, refFrames, refStep;
extern unsigned refSeed;
extern const char *refOut;
int envi(const char *n, int d);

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

package moe.shizuku.server;

import android.os.Bundle;

interface IShizukuApplication {
    oneway void bindApplication(in Bundle data) = 1;
    oneway void dispatchRequestPermissionResult(int requestCode, in Bundle data) = 2;
}

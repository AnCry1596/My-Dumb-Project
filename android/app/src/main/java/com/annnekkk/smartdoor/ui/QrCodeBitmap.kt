package com.annnekkk.smartdoor.ui

import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter

private fun escapeWifiQrField(value: String): String {
    val sb = StringBuilder(value.length + 8)
    for (ch in value) {
        if (ch == '\\' || ch == ';' || ch == ',' || ch == ':' || ch == '"') {
            sb.append('\\')
        }
        sb.append(ch)
    }
    return sb.toString()
}

fun buildWifiQrPayload(ssid: String, password: String): String {
    return "WIFI:T:WPA;S:${escapeWifiQrField(ssid)};P:${escapeWifiQrField(password)};;"
}

fun generateQrImageBitmap(payload: String, sizePx: Int = 512): ImageBitmap? {
    return runCatching {
        val hints = mapOf(EncodeHintType.MARGIN to 2)
        val matrix = QRCodeWriter().encode(payload, BarcodeFormat.QR_CODE, sizePx, sizePx, hints)
        val pixels = IntArray(sizePx * sizePx)
        for (y in 0 until sizePx) {
            val offset = y * sizePx
            for (x in 0 until sizePx) {
                pixels[offset + x] = if (matrix.get(x, y)) AndroidColor.BLACK else AndroidColor.WHITE
            }
        }
        Bitmap.createBitmap(pixels, sizePx, sizePx, Bitmap.Config.ARGB_8888).asImageBitmap()
    }.getOrNull()
}

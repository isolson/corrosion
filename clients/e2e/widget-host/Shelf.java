package dev.fixture.shelf;

import android.app.Activity;
import android.appwidget.AppWidgetHost;
import android.appwidget.AppWidgetManager;
import android.content.ComponentName;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Disposable emulator host. It binds exactly the two Corrosion providers. */
public class Shelf extends Activity {
    private AppWidgetHost host;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        host = new AppWidgetHost(this, 120);
        AppWidgetManager manager = AppWidgetManager.getInstance(this);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        setContentView(layout);
        TextView status = new TextView(this);
        layout.addView(status);
        String pkg = "io.github.isolson.corrosion.tv";
        for (String name : new String[]{"RecentWidget", "UpNextWidget"}) {
            ComponentName component = new ComponentName(pkg, pkg + "." + name);
            int id = host.allocateAppWidgetId();
            Bundle options = new Bundle();
            options.putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 365);
            options.putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 280);
            options.putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, 365);
            options.putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 280);
            if (!manager.bindAppWidgetIdIfAllowed(id, component, options)) {
                status.setText("Bind unavailable");
                return;
            }
            layout.addView(host.createView(this, id, manager.getAppWidgetInfo(id)),
                new LinearLayout.LayoutParams(-1, 0, 1f));
        }
        layout.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
            String count = "Artwork " + countArt(layout);
            if (!count.contentEquals(status.getText())) status.setText(count);
        });
    }

    private static int countArt(View v) {
        if (v instanceof ImageView && ((ImageView)v).getDrawable() != null) return 1;
        if (!(v instanceof ViewGroup)) return 0;
        ViewGroup group = (ViewGroup)v;
        int count = 0;
        for (int i = 0; i < group.getChildCount(); i++) count += countArt(group.getChildAt(i));
        return count;
    }

    @Override protected void onStart() { super.onStart(); host.startListening(); }
    @Override protected void onStop() { host.stopListening(); super.onStop(); }
}
